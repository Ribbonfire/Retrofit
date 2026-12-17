use std::arch::global_asm;

use super::*;
use crate::patch::code::{self, JUMP_LEN};
use crate::patch::stub::test_unwind::unwound;

// Framed functions that call through `call rel32`, as the game's code does; each test patches only its own.
global_asm!(
    ".globl retrofit_call_test_caller",
    ".globl retrofit_call_test_site",
    ".globl retrofit_call_test_callee",
    ".p2align 4",
    "retrofit_call_test_caller:",
    ".seh_proc retrofit_call_test_caller",
    "sub rsp, 0x28",
    ".seh_stackalloc 0x28",
    ".seh_endprologue",
    "retrofit_call_test_site:",
    "call retrofit_call_test_callee",
    "add rsp, 0x28",
    "ret",
    ".seh_endproc",
    ".p2align 4",
    "retrofit_call_test_callee:",
    "lea eax, [rcx + 1]",
    "ret",
    ".globl retrofit_call_test_twice",
    ".globl retrofit_call_test_first",
    ".globl retrofit_call_test_second",
    ".globl retrofit_call_test_twice_callee",
    ".p2align 4",
    "retrofit_call_test_twice:",
    ".seh_proc retrofit_call_test_twice",
    "sub rsp, 0x28",
    ".seh_stackalloc 0x28",
    ".seh_endprologue",
    "retrofit_call_test_first:",
    "call retrofit_call_test_twice_callee",
    "mov ecx, eax",
    "retrofit_call_test_second:",
    "call retrofit_call_test_twice_callee",
    "add rsp, 0x28",
    "ret",
    ".seh_endproc",
    ".p2align 4",
    "retrofit_call_test_twice_callee:",
    "lea eax, [rcx + 1]",
    "ret",
    // Two calls more than a page apart with a jump over the gap, so the span made writable covers two pages.
    ".globl retrofit_call_test_apart",
    ".globl retrofit_call_test_near",
    ".globl retrofit_call_test_far",
    ".globl retrofit_call_test_apart_callee",
    ".p2align 4",
    "retrofit_call_test_apart:",
    ".seh_proc retrofit_call_test_apart",
    "sub rsp, 0x28",
    ".seh_stackalloc 0x28",
    ".seh_endprologue",
    "retrofit_call_test_near:",
    "call retrofit_call_test_apart_callee",
    "mov ecx, eax",
    "jmp retrofit_call_test_apart_over",
    ".skip 4096, 0xcc",
    "retrofit_call_test_apart_over:",
    "retrofit_call_test_far:",
    "call retrofit_call_test_apart_callee",
    "add rsp, 0x28",
    "ret",
    ".seh_endproc",
    ".p2align 4",
    "retrofit_call_test_apart_callee:",
    "lea eax, [rcx + 1]",
    "ret",
);

unsafe extern "C" {
    fn retrofit_call_test_caller(x: u32) -> u32;
    fn retrofit_call_test_callee(x: u32) -> u32;
    static retrofit_call_test_site: u8;
    fn retrofit_call_test_twice(x: u32) -> u32;
    fn retrofit_call_test_twice_callee(x: u32) -> u32;
    static retrofit_call_test_first: u8;
    static retrofit_call_test_second: u8;
    fn retrofit_call_test_apart(x: u32) -> u32;
    fn retrofit_call_test_apart_callee(x: u32) -> u32;
    static retrofit_call_test_near: u8;
    static retrofit_call_test_far: u8;
}

extern "C" fn plus_ten(x: u32) -> u32 {
    x + 10
}

#[test]
fn a_retargeted_call_reaches_ours_through_a_jump_and_the_function_it_reached_stays() {
    let site = (&raw const retrofit_call_test_site).cast_mut();
    let callee = retrofit_call_test_callee as *const () as usize;
    // SAFETY: the test function takes x in ecx and returns eax, as declared; only this test runs or patches it.
    unsafe {
        assert_eq!(retrofit_call_test_caller(5), 6);
        assert_eq!(reached_from(site), Some(callee));
    }

    let ours: extern "C" fn(u32) -> u32 = plus_ten;
    // SAFETY: the site is the call above, in this test binary's code. No other thread runs it, and `plus_ten` has
    // the callee's signature.
    unsafe { retarget(site, callee, ours as usize) }.expect("retargeted");
    // SAFETY: as above.
    let jump = unsafe { reached_from(site) }.expect("a call still");
    // SAFETY: as above.
    unsafe {
        assert_eq!(retrofit_call_test_caller(5), 15);
        assert_eq!(
            retrofit_call_test_callee(5),
            6,
            "the function it reached stays"
        );
    }
    // SAFETY: the call reaches the published jump, `JUMP_LEN` mapped bytes.
    let code = unsafe { std::slice::from_raw_parts(jump as *const u8, JUMP_LEN) };
    assert_eq!(code, code::jump_to(ours as usize));

    // SAFETY: the site is valid as above, and the call is refused before anything is written.
    let again = unsafe { retarget(site, callee, ours as usize) };
    assert!(
        matches!(again, Err(RetargetError::Foreign(Some(reached))) if reached == jump),
        "{again:?}"
    );
}

#[test]
fn two_calls_share_one_jump_and_both_reach_ours() {
    let sites = [
        (&raw const retrofit_call_test_first).cast_mut(),
        (&raw const retrofit_call_test_second).cast_mut(),
    ];
    let callee = retrofit_call_test_twice_callee as *const () as usize;
    // SAFETY: the test function takes x in ecx and returns eax, as declared; only this test runs or patches it.
    unsafe { assert_eq!(retrofit_call_test_twice(5), 7) };

    let ours: extern "C" fn(u32) -> u32 = plus_ten;
    // SAFETY: as above; no other thread runs them, and plus_ten takes and returns what the callee does.
    unsafe { retarget_all(&sites, callee, ours as usize) }.expect("retargeted");
    // SAFETY: as above.
    unsafe {
        assert_ne!(reached_from(sites[0]), Some(callee));
        assert_eq!(reached_from(sites[0]), reached_from(sites[1]));
        assert_eq!(retrofit_call_test_twice(5), 25);
        assert_eq!(
            retrofit_call_test_twice_callee(5),
            6,
            "the function they reached stays"
        );
    }
}

#[test]
fn two_calls_on_different_pages_are_both_written() {
    let sites = [
        (&raw const retrofit_call_test_near).cast_mut(),
        (&raw const retrofit_call_test_far).cast_mut(),
    ];
    let page = 4096;
    assert_ne!(sites[0] as usize / page, (sites[1] as usize + 1) / page);
    let callee = retrofit_call_test_apart_callee as *const () as usize;
    // SAFETY: the test function takes x in ecx and returns eax, as declared; only this test runs or patches it.
    unsafe { assert_eq!(retrofit_call_test_apart(5), 7) };

    let ours: extern "C" fn(u32) -> u32 = plus_ten;
    // SAFETY: as above; no other thread runs them, and plus_ten takes and returns what the callee does.
    unsafe { retarget_all(&sites, callee, ours as usize) }.expect("retargeted");
    // SAFETY: as above.
    unsafe {
        assert_ne!(reached_from(sites[0]), Some(callee));
        assert_eq!(reached_from(sites[0]), reached_from(sites[1]));
        assert_eq!(retrofit_call_test_apart(5), 25);
    }
}

#[test]
fn one_foreign_site_among_several_leaves_every_site_untouched() {
    let mut calls = [[0u8; CALL_LEN]; 2];
    let callee = calls.as_ptr() as usize + 0x100;
    for call in &mut calls {
        let next = call.as_ptr() as usize + CALL_LEN;
        call[0] = CALL_REL32;
        call[1..].copy_from_slice(&((callee - next) as i32).to_le_bytes());
    }
    let good = calls[0];
    calls[1][1] ^= 1;
    let changed = calls[1];
    let sites = [calls[0].as_mut_ptr(), calls[1].as_mut_ptr()];
    // SAFETY: live local arrays; refused before anything is written.
    let refused = unsafe { retarget_all(&sites, callee, 0x2000) };
    assert!(
        matches!(refused, Err(RetargetError::Foreign(Some(_)))),
        "{refused:?}"
    );
    assert_eq!(calls, [good, changed]);
    // SAFETY: an empty slice, so nothing is read or written.
    let none = unsafe { retarget_all(&[], callee, 0x2000) };
    assert!(matches!(none, Err(RetargetError::NoSite)), "{none:?}");
}

#[test]
fn a_site_without_a_call_to_the_expected_function_is_refused_untouched() {
    let mut no_call = [0x90u8; CALL_LEN];
    // SAFETY: a live local array; refused before anything is written.
    let refused = unsafe { retarget(no_call.as_mut_ptr(), 0x1000, 0x2000) };
    assert!(
        matches!(refused, Err(RetargetError::Foreign(None))),
        "{refused:?}"
    );
    assert_eq!(no_call, [0x90; CALL_LEN]);

    // call rel32 -0x10: back to 11 bytes before the site.
    let mut elsewhere = [0xe8, 0xf0, 0xff, 0xff, 0xff];
    let site = elsewhere.as_mut_ptr();
    let reached = site as usize + CALL_LEN - 0x10;
    // SAFETY: as above.
    let refused = unsafe { retarget(site, reached + 1, 0x2000) };
    assert!(
        matches!(refused, Err(RetargetError::Foreign(Some(found))) if found == reached),
        "{refused:?}"
    );
    assert_eq!(elsewhere, [0xe8, 0xf0, 0xff, 0xff, 0xff]);
}

#[test]
fn unwinding_from_a_published_jump_returns_to_the_call() {
    let caller = retrofit_call_test_caller as *const () as usize;
    // Any address in this binary's code serves as the site: it picks the image the jump is published near.
    // SAFETY: the jump's target is 0, but it is only unwound through, never run.
    let start = unsafe { stub::publish_jump(caller, 0) }.expect("published");
    let mut stack = [0u64; 4];
    stack[1] = 0xcccc_0000_0000_0005;
    let rsp = stack.as_ptr() as usize + 8;
    let context = unwound(start, rsp);
    assert_eq!(context.Rip, 0xcccc_0000_0000_0005);
    assert_eq!(context.Rsp, (rsp + 8) as u64);
}
