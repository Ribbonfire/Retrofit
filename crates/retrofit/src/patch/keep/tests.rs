use std::arch::{asm, global_asm};
use std::cell::Cell;

use crate::patch::stub::test_unwind::unwound;

/// The volatile registers except rax: rcx, rdx, r8-r11, then xmm0-xmm5 as two halves each.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Volatiles(pub [u64; 18]);

impl Volatiles {
    pub fn marked() -> Self {
        Self(std::array::from_fn(|index| {
            0x1111_2222_3333_0000 + index as u64
        }))
    }
}

/// Calls `target` with the volatile registers loaded from `registers` and returns their values afterwards, along
/// with rax.
///
/// # Safety
/// `target` can be called with the arguments `registers` puts in rcx, rdx, r8 and r9.
pub unsafe fn registers_after(target: usize, mut registers: Volatiles) -> (Volatiles, u64) {
    let answer: u64;
    // SAFETY: the caller guarantees `target` accepts these arguments, and the trampoline preserves every register an
    // `extern "C"` function must preserve.
    unsafe {
        asm!(
            "call {call}",
            call = sym retrofit_keep_test_call,
            inout("rax") target as u64 => answer,
            in("rcx") &raw mut registers,
            clobber_abi("C"),
        );
    }
    (registers, answer)
}

/// The return address of the call `registers_after` makes.
pub fn return_of_the_call() -> usize {
    &raw const retrofit_keep_test_return as usize
}

// Takes the target in rax and a `Volatiles` in rcx; loads the registers, calls the target and stores them back.
global_asm!(
    ".globl retrofit_keep_test_call",
    ".globl retrofit_keep_test_return",
    ".p2align 4",
    "retrofit_keep_test_call:",
    ".seh_proc retrofit_keep_test_call",
    "push rbx",
    ".seh_pushreg rbx",
    "sub rsp, 0x20",
    ".seh_stackalloc 0x20",
    ".seh_endprologue",
    "mov rbx, rcx",
    "mov rcx, [rbx]",
    "mov rdx, [rbx + 0x8]",
    "mov r8, [rbx + 0x10]",
    "mov r9, [rbx + 0x18]",
    "mov r10, [rbx + 0x20]",
    "mov r11, [rbx + 0x28]",
    "movups xmm0, [rbx + 0x30]",
    "movups xmm1, [rbx + 0x40]",
    "movups xmm2, [rbx + 0x50]",
    "movups xmm3, [rbx + 0x60]",
    "movups xmm4, [rbx + 0x70]",
    "movups xmm5, [rbx + 0x80]",
    "call rax",
    "retrofit_keep_test_return:",
    "mov [rbx], rcx",
    "mov [rbx + 0x8], rdx",
    "mov [rbx + 0x10], r8",
    "mov [rbx + 0x18], r9",
    "mov [rbx + 0x20], r10",
    "mov [rbx + 0x28], r11",
    "movups [rbx + 0x30], xmm0",
    "movups [rbx + 0x40], xmm1",
    "movups [rbx + 0x50], xmm2",
    "movups [rbx + 0x60], xmm3",
    "movups [rbx + 0x70], xmm4",
    "movups [rbx + 0x80], xmm5",
    "add rsp, 0x20",
    "pop rbx",
    "ret",
    ".seh_endproc",
);

unsafe extern "C" {
    fn retrofit_keep_test_call();
    static retrofit_keep_test_return: u8;
}

thread_local! {
    static ASKED: Cell<[u64; 4]> = const { Cell::new([0; 4]) };
}

#[unsafe(naked)]
unsafe extern "C" fn entry(_a: u64, _b: u64, _c: u64, _d: u64) -> u64 {
    call_keeping_registers!(entry => clobbers)
}

unsafe extern "C" fn clobbers(a: u64, b: u64, c: u64, d: u64) -> u64 {
    ASKED.set([a, b, c, d]);
    // SAFETY: writes registers any `extern "C"` function may write, all declared.
    unsafe {
        asm!(
            "xor ecx, ecx",
            "xor edx, edx",
            "xor r8d, r8d",
            "xor r9d, r9d",
            "xor r10d, r10d",
            "xor r11d, r11d",
            "xorps xmm0, xmm0",
            "xorps xmm1, xmm1",
            "xorps xmm2, xmm2",
            "xorps xmm3, xmm3",
            "xorps xmm4, xmm4",
            "xorps xmm5, xmm5",
            clobber_abi("C"),
        );
    }
    0x77
}

#[test]
fn every_volatile_register_but_rax_comes_back_and_the_function_gets_its_arguments() {
    let before = Volatiles::marked();
    // SAFETY: `entry` takes any four integers.
    let (after, answer) = unsafe { registers_after(entry as *const () as usize, before) };
    assert_eq!(after, before);
    assert_eq!(answer, 0x77);
    assert_eq!(ASKED.get(), before.0[..4]);
}

#[test]
fn an_unwind_out_of_the_function_passes_the_entry() {
    const FRAME: usize = 0xb8;
    const SUB_RSP_LEN: usize = 7;
    let mut stack = [0u64; 32];
    stack[FRAME / 8] = 0xcccc_0000_0000_0005;
    let rsp = stack.as_mut_ptr() as usize;
    let context = unwound(entry as *const () as usize + SUB_RSP_LEN, rsp);
    assert_eq!(context.Rip, 0xcccc_0000_0000_0005);
    assert_eq!(context.Rsp, (rsp + FRAME + 8) as u64);
}
