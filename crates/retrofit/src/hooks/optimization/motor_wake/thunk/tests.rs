use std::arch::global_asm;
use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use super::super::test_activate;
use super::*;
use crate::patch::keep::call_keeping_registers;
use crate::patch::keep::tests::{Volatiles, registers_after, return_of_the_call};
use crate::patch::stub::test_unwind::unwound;
use crate::patch::stub::{self, JumpedFrom};

// A caller of activate framed like the game's joints: it puts the joint in rdi and the hinge in rbx, as
// RotationalJoint::vf27 has them, and calls the stub from one of four call instructions. Three of their return
// addresses are the wakes the stub recognises; the fourth stands for any other caller. It returns whether rdi and rbx
// came back from the call unchanged, as vf27 needs them after its activate calls.
//
// retrofit_wake_test_call(body, force, joint, hinge, stub, site): rcx, edx, r8, r9, then [rsp+0x28] and [rsp+0x30] at
// entry, 0x48 higher after the two pushes and the allocation (home space, padding, the joint's and hinge's copies),
// which leave rsp 16-aligned for the call.
global_asm!(
    ".globl retrofit_wake_test_call",
    ".globl retrofit_wake_test_bearing_a_return",
    ".globl retrofit_wake_test_bearing_b_return",
    ".globl retrofit_wake_test_piston_return",
    ".p2align 4",
    "retrofit_wake_test_call:",
    ".seh_proc retrofit_wake_test_call",
    "push rbx",
    ".seh_pushreg rbx",
    "push rdi",
    ".seh_pushreg rdi",
    "sub rsp, 0x38",
    ".seh_stackalloc 0x38",
    ".seh_endprologue",
    "mov rdi, r8",
    "mov rbx, r9",
    "mov [rsp + 0x28], r8",
    "mov [rsp + 0x30], r9",
    "mov rax, [rsp + 0x70]",
    "mov r10d, [rsp + 0x78]",
    "cmp r10d, 1",
    "je retrofit_wake_test_call_bearing_a",
    "cmp r10d, 2",
    "je retrofit_wake_test_call_bearing_b",
    "cmp r10d, 3",
    "je retrofit_wake_test_call_piston",
    "call rax",
    "jmp retrofit_wake_test_done",
    "retrofit_wake_test_call_bearing_a:",
    "call rax",
    "retrofit_wake_test_bearing_a_return:",
    "jmp retrofit_wake_test_done",
    "retrofit_wake_test_call_bearing_b:",
    "call rax",
    "retrofit_wake_test_bearing_b_return:",
    "jmp retrofit_wake_test_done",
    "retrofit_wake_test_call_piston:",
    "call rax",
    "retrofit_wake_test_piston_return:",
    "retrofit_wake_test_done:",
    "xor eax, eax",
    "cmp rdi, [rsp + 0x28]",
    "jne retrofit_wake_test_registers_changed",
    "cmp rbx, [rsp + 0x30]",
    "jne retrofit_wake_test_registers_changed",
    "mov eax, 1",
    "retrofit_wake_test_registers_changed:",
    "add rsp, 0x38",
    "pop rdi",
    "pop rbx",
    "ret",
    ".seh_endproc",
);

// The leaf the stub stands in for: no SEH directives, so no unwind data, as activate has none.
global_asm!(
    ".globl retrofit_wake_test_activate",
    ".p2align 4",
    "retrofit_wake_test_activate:",
    "ret",
);

// Every call to the decision goes through here: it counts the entries whose rsp is not 8 below a multiple of 16, the
// alignment a call must leave, then continues into `decide`.
global_asm!(
    ".globl retrofit_wake_test_decide",
    ".p2align 4",
    "retrofit_wake_test_decide:",
    "lock inc qword ptr [rip + {entries}]",
    "mov rax, rsp",
    "and eax, 0xf",
    "cmp eax, 8",
    "je retrofit_wake_test_decide_aligned",
    "lock inc qword ptr [rip + {misaligned}]",
    "retrofit_wake_test_decide_aligned:",
    "jmp {decide}",
    entries = sym DECIDE_ENTRIES,
    misaligned = sym DECIDE_MISALIGNED,
    decide = sym decide,
);

static DECIDE_ENTRIES: AtomicU64 = AtomicU64::new(0);
static DECIDE_MISALIGNED: AtomicU64 = AtomicU64::new(0);

unsafe extern "C" {
    fn retrofit_wake_test_call(
        body: *mut u8,
        force: u32,
        joint: usize,
        hinge: usize,
        stub: usize,
        site: u32,
    ) -> bool;
    fn retrofit_wake_test_decide(kind: u32, joint: usize, hinge: usize) -> bool;
    static retrofit_wake_test_bearing_a_return: u8;
    static retrofit_wake_test_bearing_b_return: u8;
    static retrofit_wake_test_piston_return: u8;
    static retrofit_wake_test_activate: u8;
}

#[derive(Clone, Copy, Debug)]
enum Site {
    Other = 0,
    BearingA = 1,
    BearingB = 2,
    Piston = 3,
}

// Nonzero low bytes, so a forceActivation register left holding the joint would read as true.
const JOINT: usize = 0x7ff6_1234_5601;
const HINGE: usize = 0x7ff6_4321_0a07;

// btCollisionObject's fields activate reads and writes.
const FLAGS: usize = 0xe8;
const STATE: usize = 0xf8;
const DEACTIVATION_TIME: usize = 0xfc;
const SLEEPING: u32 = 2;
const ACTIVE: u32 = 1;
const STATIC_OBJECT: u8 = 1;

thread_local! {
    static ANSWER: Cell<bool> = const { Cell::new(false) };
    static ASKED: Cell<Option<(u32, usize, usize)>> = const { Cell::new(None) };
}

unsafe extern "C" fn decide(kind: u32, joint: usize, hinge: usize) -> bool {
    ASKED.set(Some((kind, joint, hinge)));
    ANSWER.get()
}

fn targets() -> Targets {
    Targets {
        decide: retrofit_wake_test_decide as *const () as usize,
        bearing_a_return: &raw const retrofit_wake_test_bearing_a_return as usize,
        bearing_b_return: &raw const retrofit_wake_test_bearing_b_return as usize,
        piston_return: &raw const retrofit_wake_test_piston_return as usize,
    }
}

fn published() -> (usize, &'static Thunk) {
    static STUB: OnceLock<(usize, Thunk)> = OnceLock::new();
    let (stub, thunk) = STUB.get_or_init(|| {
        let thunk = assemble(test_activate::bytes(), targets());
        // SAFETY: a leaf in this test binary's code; every call of the stub comes from retrofit_wake_test_call's calls,
        // with the return address on top of the stack.
        let stub = unsafe {
            stub::publish(
                &thunk.code,
                &thunk.frames,
                JumpedFrom::LeafEntry(&raw const retrofit_wake_test_activate as usize),
            )
        }
        .expect("published");
        (stub, thunk)
    });
    (*stub, thunk)
}

#[repr(C, align(16))]
struct Body([u8; 0x100]);

impl Body {
    fn new(state: u32, flags: u8) -> Self {
        let mut body = Self([0; 0x100]);
        body.0[STATE..STATE + 4].copy_from_slice(&state.to_le_bytes());
        body.0[DEACTIVATION_TIME..DEACTIVATION_TIME + 4].copy_from_slice(&1.5f32.to_le_bytes());
        body.0[FLAGS] = flags;
        body
    }

    fn state(&self) -> u32 {
        u32::from_le_bytes(self.0[STATE..STATE + 4].try_into().expect("4 bytes"))
    }

    fn deactivation_time(&self) -> f32 {
        f32::from_le_bytes(
            self.0[DEACTIVATION_TIME..DEACTIVATION_TIME + 4]
                .try_into()
                .expect("4 bytes"),
        )
    }
}

// Calls the stub from `site` for `body`, with the decision returning `answer`; returns what the decision was asked.
fn wake(site: Site, body: &mut Body, force: bool, answer: bool) -> Option<(u32, usize, usize)> {
    let (stub, _) = published();
    ASKED.set(None);
    ANSWER.set(answer);
    // SAFETY: the stub runs activate's bytes on `body`, which holds every field they reach, or the decision above.
    let kept = unsafe {
        retrofit_wake_test_call(
            body.0.as_mut_ptr(),
            u32::from(force),
            JOINT,
            HINGE,
            stub,
            site as u32,
        )
    };
    assert!(kept, "{site:?}: rdi and rbx back as the caller had them");
    ASKED.take()
}

#[test]
fn the_decision_is_entered_with_the_stack_aligned_for_a_call() {
    for site in [Site::BearingA, Site::BearingB, Site::Piston] {
        let before = DECIDE_ENTRIES.load(Ordering::Relaxed);
        wake(site, &mut Body::new(SLEEPING, 0), true, false);
        assert!(
            DECIDE_ENTRIES.load(Ordering::Relaxed) > before,
            "{site:?}: asked"
        );
    }
    assert_eq!(DECIDE_MISALIGNED.load(Ordering::Relaxed), 0);
}

#[test]
fn any_other_caller_runs_activate_without_asking() {
    let mut sleeping = Body::new(SLEEPING, 0);
    assert_eq!(wake(Site::Other, &mut sleeping, false, true), None);
    assert_eq!(sleeping.state(), ACTIVE);
    assert_eq!(sleeping.deactivation_time(), 0.0);

    // forceActivation in dl reaches activate's own test of it.
    let mut static_object = Body::new(SLEEPING, STATIC_OBJECT);
    wake(Site::Other, &mut static_object, false, true);
    assert_eq!(static_object.state(), SLEEPING);
    wake(Site::Other, &mut static_object, true, true);
    assert_eq!(static_object.state(), ACTIVE);
}

#[test]
fn each_wake_asks_with_its_kind_joint_and_hinge_and_a_dropped_one_leaves_the_body() {
    for (site, asked) in [
        (Site::BearingA, (BEARING_A, JOINT, HINGE)),
        (Site::BearingB, (BEARING_B, JOINT, HINGE)),
        (Site::Piston, (PISTON, HINGE, 0)),
    ] {
        let mut body = Body::new(SLEEPING, 0);
        assert_eq!(wake(site, &mut body, true, true), Some(asked), "{site:?}");
        assert_eq!(body.state(), SLEEPING, "{site:?}");
        assert_eq!(body.deactivation_time(), 1.5, "{site:?}");
    }
}

#[test]
fn a_kept_wake_runs_activate_with_its_own_arguments() {
    for site in [Site::BearingA, Site::BearingB, Site::Piston] {
        let mut body = Body::new(SLEEPING, 0);
        assert!(wake(site, &mut body, false, false).is_some());
        assert_eq!(body.state(), ACTIVE, "{site:?}: rcx back");
        assert_eq!(body.deactivation_time(), 0.0, "{site:?}");

        let mut static_object = Body::new(SLEEPING, STATIC_OBJECT);
        wake(site, &mut static_object, false, false);
        assert_eq!(static_object.state(), SLEEPING, "{site:?}: rdx back, false");
        wake(site, &mut static_object, true, false);
        assert_eq!(static_object.state(), ACTIVE, "{site:?}: rdx back, true");
    }
}

#[test]
fn unwinding_from_any_frame_of_the_stub_returns_to_the_caller() {
    let (stub, thunk) = published();
    let [dispatch, motor, decided] = &thunk.frames;
    let allocated = usize::from(motor.allocation.expect("the motor frame allocates").ends_at);
    const TOP: usize = 0x40;
    let mut stack = [0u64; 32];
    stack[TOP / 8] = 0xcccc_0000_0000_0005;
    let entry_rsp = stack.as_mut_ptr() as usize + TOP;
    let below = entry_rsp - usize::from(MOTOR_FRAME);
    let places = [
        (dispatch.range.start, entry_rsp),
        (dispatch.range.end - 1, entry_rsp),
        (motor.range.start, entry_rsp),
        (motor.range.start + allocated, below),
        (motor.range.end - 4, below),
        (decided.range.start, entry_rsp),
        (decided.range.end - 1, entry_rsp),
    ];
    for (offset, rsp) in places {
        let context = unwound(stub + offset, rsp);
        assert_eq!(
            context.Rip, 0xcccc_0000_0000_0005,
            "offset {offset}: return address"
        );
        assert_eq!(context.Rsp, (entry_rsp + 8) as u64, "offset {offset}: rsp");
    }
}

#[unsafe(naked)]
unsafe extern "C" fn decide_entry(_kind: u32, _joint: usize, _hinge: usize) -> bool {
    call_keeping_registers!(decide_entry => decide)
}

// A stub that takes the call `registers_after` makes for the wake `kind`, or for any other caller.
fn stub_called_as(kind: Option<u32>) -> usize {
    let return_of = |wake| {
        if kind == Some(wake) {
            return_of_the_call()
        } else {
            usize::MAX
        }
    };
    let thunk = assemble(
        test_activate::bytes(),
        Targets {
            decide: decide_entry as *const () as usize,
            bearing_a_return: return_of(BEARING_A),
            bearing_b_return: return_of(BEARING_B),
            piston_return: return_of(PISTON),
        },
    );
    // SAFETY: as in `published`; every call of the stub comes from `registers_after`.
    unsafe {
        stub::publish(
            &thunk.code,
            &thunk.frames,
            JumpedFrom::LeafEntry(&raw const retrofit_wake_test_activate as usize),
        )
    }
    .expect("published")
}

#[test]
fn every_caller_gets_its_registers_back_as_activate_leaves_them() {
    let mut body = Body::new(SLEEPING, 0);
    let mut before = Volatiles::marked();
    before.0[0] = body.0.as_mut_ptr() as u64;
    for kind in [None, Some(BEARING_A), Some(BEARING_B), Some(PISTON)] {
        let stub = stub_called_as(kind);
        for dropped in [false, true] {
            ASKED.set(None);
            ANSWER.set(dropped);
            // SAFETY: rcx is a body holding every field activate reaches.
            let (after, _) = unsafe { registers_after(stub, before) };
            assert_eq!(after, before, "{kind:?}, dropped {dropped}");
            assert_eq!(ASKED.take().map(|asked| asked.0), kind);
        }
    }
}
