//! The forced-fault test build (feature `forced-fault`, never packaged). Retrofit's own code faults at the first
//! solveMLCP call, so the crash marker and the refusal at the next start can be checked in the real game.
//!
//! The record-only handler is unchanged. A second handler, added after it and so called after it, ends the process
//! once the marker is written, so the deliberate crash never reaches the game's crash reporter and its developers.
//! The build faults only when both handlers are installed; otherwise it runs as a normal build and logs why.

use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::EXCEPTION_ILLEGAL_INSTRUCTION;
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

use crate::module::Pinned;

/// The log line of an armed build, so a test build is never mistaken for a real one.
pub const BUILD_LINE: &str = "forced-fault test build: Retrofit's code faults at the first solveMLCP call, and the \
                              process ends once the crash marker is written";
const UNWATCHED_LINE: &str =
    "forced-fault test build: not armed, the fault watch is off, so nothing would write the marker";
const REFUSED_LINE: &str = "forced-fault test build: not armed, Windows refused the ending handler";
// Exit code of a process this build ended: 0xF0F0, for "forced fault".
const EXIT_CODE: u32 = 0xF0F0;

static ARMED: AtomicBool = AtomicBool::new(false);
static FAULTING: AtomicBool = AtomicBool::new(false);

/// Adds the terminating handler and arms the fault, provided the record-only handler is installed (`watching`).
/// Returns the log line.
pub fn arm(watching: bool, _pinned: &Pinned) -> &'static str {
    if !watching {
        return UNWATCHED_LINE;
    }
    // SAFETY: `end_after_record` stays callable for the life of the process: `_pinned` proves Retrofit's module is
    // never unloaded.
    let handler = unsafe { AddVectoredExceptionHandler(0, Some(end_after_record)) };
    if handler.is_null() {
        return REFUSED_LINE;
    }
    ARMED.store(true, Ordering::Release);
    BUILD_LINE
}

/// Faults with an illegal instruction inside Retrofit's image, on the first call of an armed build only.
pub fn fault_first_call() {
    if !ARMED.load(Ordering::Acquire) || FAULTING.swap(true, Ordering::Relaxed) {
        return;
    }
    // SAFETY: UD2 raises EXCEPTION_ILLEGAL_INSTRUCTION here by design; it touches no memory or stack, and the
    // handlers end the process, so execution never continues past it.
    unsafe { std::arch::asm!("ud2", options(noreturn, nomem, nostack)) }
}

unsafe extern "system" fn end_after_record(pointers: *mut EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows passes a valid EXCEPTION_POINTERS, and the record inside it, for the length of the call.
    let record = unsafe { pointers.as_ref().and_then(|p| p.ExceptionRecord.as_ref()) };
    let ours = record.is_some_and(|record| record.ExceptionCode == EXCEPTION_ILLEGAL_INSTRUCTION);
    if ours && FAULTING.load(Ordering::Relaxed) {
        // SAFETY: the process's own pseudo handle; ending it is this handler's whole purpose.
        unsafe { TerminateProcess(GetCurrentProcess(), EXIT_CODE) };
    }
    EXCEPTION_CONTINUE_SEARCH
}

#[cfg(test)]
mod tests {
    use super::*;

    // Never arms: an armed fault would end the test process.
    #[test]
    fn without_the_fault_watch_the_build_stays_unarmed_and_never_faults() {
        let pinned = crate::module::pin_self().expect("the test binary can be pinned");
        assert_eq!(arm(false, &pinned), UNWATCHED_LINE);
        assert!(!ARMED.load(Ordering::Acquire));
        fault_first_call();
        assert!(!FAULTING.load(Ordering::Relaxed));
    }
}
