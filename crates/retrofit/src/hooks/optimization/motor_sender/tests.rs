use std::arch::global_asm;
use std::cell::Cell;
use std::ffi::c_void;
use std::ptr;

use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;

use super::*;

// A hold loop's call of vf39 through a register: retrofit_sender_test_call(joint, speed, impulse, target) leaves the
// first three arguments in place and calls the fourth, so `target` sees a call that returns to
// retrofit_sender_test_loop_return.
global_asm!(
    ".globl retrofit_sender_test_call",
    ".globl retrofit_sender_test_loop_return",
    ".p2align 4",
    "retrofit_sender_test_call:",
    ".seh_proc retrofit_sender_test_call",
    "sub rsp, 0x28",
    ".seh_stackalloc 0x28",
    ".seh_endprologue",
    "call r9",
    "retrofit_sender_test_loop_return:",
    "add rsp, 0x28",
    "ret",
    ".seh_endproc",
);

unsafe extern "C-unwind" {
    fn retrofit_sender_test_call(
        joint: *mut u8,
        speed: f32,
        impulse: f32,
        target: SetMotorVelocityFn,
    );
}

unsafe extern "C" {
    static retrofit_sender_test_loop_return: u8;
}

thread_local! {
    static PASSED_ON: Cell<Option<(usize, f32, f32)>> = const { Cell::new(None) };
    static RECORD_RETURNS_TO: Cell<Option<usize>> = const { Cell::new(None) };
    static THROWS: Cell<bool> = const { Cell::new(false) };
}

// What `game_vf39` unwinds with, standing in for a C++ exception of the game's.
struct Thrown;

// The game's vf39: records its arguments and the address `record`, its caller, returns to, and unwinds when the test
// asks it to.
unsafe extern "C-unwind" fn game_vf39(joint: *mut u8, speed: f32, impulse: f32) {
    PASSED_ON.set(Some((joint as usize, speed, impulse)));
    // Skip this function's own frame, then take its return into `record` and `record`'s return.
    let mut frames = [ptr::null_mut::<c_void>(); 2];
    // SAFETY: room for the two frames requested; no hash wanted.
    let captured = unsafe { RtlCaptureStackBackTrace(1, 2, frames.as_mut_ptr(), ptr::null_mut()) };
    RECORD_RETURNS_TO.set((captured == 2).then(|| frames[1] as usize));
    if THROWS.get() {
        std::panic::resume_unwind(Box::new(Thrown));
    }
}

// RECORDER is set once per process, so every test sets it here to the same recorder.
fn install_test_recorder() {
    let _ = RECORDER.get_or_init(|| Recorder {
        original: game_vf39,
        loop_returns: [0x1000, &raw const retrofit_sender_test_loop_return as usize],
    });
}

#[test]
fn record_notes_whether_a_hold_loop_called_and_passes_the_call_on() {
    install_test_recorder();
    let (from_the_loop, from_elsewhere) = (0x5_0000_0010usize, 0x5_0000_0020usize);
    assert_eq!(from_loop(from_the_loop), None, "no vf39 call yet");

    // SAFETY: `record_entry` has vf39's signature and gets the joint and floats a loop would pass.
    unsafe { retrofit_sender_test_call(from_the_loop as *mut u8, 0.25, 7.5, record_entry) };
    assert_eq!(from_loop(from_the_loop), Some(true));
    assert_eq!(PASSED_ON.take(), Some((from_the_loop, 0.25, 7.5)));
    assert_eq!(
        RECORD_RETURNS_TO.take(),
        Some(&raw const retrofit_sender_test_loop_return as usize),
        "record returns straight to the loop: the entry keeps no frame of its own"
    );

    // SAFETY: as above, called from this test instead of a loop.
    unsafe { record_entry(from_elsewhere as *mut u8, -1.0, 2.0) };
    assert_eq!(from_loop(from_elsewhere), Some(false));
    assert_eq!(PASSED_ON.take(), Some((from_elsewhere, -1.0, 2.0)));

    // The same joint commanded later from elsewhere keeps only its last sender.
    // SAFETY: as above.
    unsafe { record_entry(from_the_loop as *mut u8, 0.0, 7.5) };
    assert_eq!(from_loop(from_the_loop), Some(false));
}

// The game's exception passes through `record` and the entry to the loop's caller, after the note is made. This test
// cannot show that the entry keeps no frame: the unwinder steps over a slot it has no unwind data for as if it were a
// leaf's return address, so an entry with one extra slot unwinds as well. The test above covers that.
#[test]
fn an_unwind_from_the_games_vf39_passes_record_and_reaches_the_loops_caller() {
    install_test_recorder();
    let joint = 0x5_0000_0030usize;
    THROWS.set(true);
    let caught = std::panic::catch_unwind(|| {
        // SAFETY: as in the test above; the game's vf39 unwinds out of it.
        unsafe { retrofit_sender_test_call(joint as *mut u8, 0.5, 1.0, record_entry) };
    });
    THROWS.set(false);
    let thrown = caught.expect_err("the unwind reached this frame");
    assert!(thrown.is::<Thrown>(), "the game's own unwind, not another");
    assert_eq!(PASSED_ON.take(), Some((joint, 0.5, 1.0)));
    assert_eq!(from_loop(joint), Some(true), "noted before the call");
}
