//! Records failures in Retrofit's own code.
//!
//! The first panic message is kept for the log, since the game has no console and the default hook's output would go
//! nowhere. A hardware fault in Retrofit's own image or in code it generated leaves the crash marker, which keeps
//! Retrofit off at the next start; `fault` lists the failures it cannot see.

mod fault;
#[cfg(feature = "forced-fault")]
pub mod forced;
mod marker;

use std::any::Any;
use std::panic::PanicHookInfo;
use std::sync::OnceLock;

pub use fault::{Generated, watch_faults, watch_generated};
pub use marker::{FILE_NAME as MARKER_FILE_NAME, MarkerPath, left_in, note_noticed, noticed};

static FIRST_PANIC: OnceLock<String> = OnceLock::new();

/// Replaces the default panic hook, which writes to a console the game does not have and, with RUST_BACKTRACE
/// set, would load dbghelp to capture a backtrace. Each Rust DLL has its own hook, so only Retrofit's panics
/// arrive here.
pub fn record_panics() {
    std::panic::set_hook(Box::new(|info| keep_first(&FIRST_PANIC, info)));
}

fn keep_first(kept: &OnceLock<String>, info: &PanicHookInfo<'_>) {
    let _ = kept.set(describe(info));
}

pub fn first_panic() -> Option<&'static str> {
    FIRST_PANIC.get().map(String::as_str)
}

fn describe(info: &PanicHookInfo<'_>) -> String {
    let message = panic_message(info.payload());
    match info.location() {
        Some(place) => format!("{message} ({}:{})", place.file(), place.line()),
        None => message.to_owned(),
    }
}

/// The message of a panic, read from its payload.
pub fn panic_message(payload: &(dyn Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("no message")
}

#[cfg(test)]
mod tests {
    use std::{panic, thread};

    use super::*;

    #[test]
    fn a_panic_message_is_read_from_either_payload() {
        let text = panic::catch_unwind(|| panic!("plain")).expect_err("it panicked");
        assert_eq!(panic_message(&*text), "plain");
        let formatted = panic::catch_unwind(|| panic!("{}", 7)).expect_err("it panicked");
        assert_eq!(panic_message(&*formatted), "7");
        assert_eq!(panic_message(&()), "no message");
    }

    #[test]
    fn the_first_panic_is_kept_with_its_place() {
        static KEPT: OnceLock<String> = OnceLock::new();
        // The hook is process-wide, and other tests panic on their own threads meanwhile.
        let here = thread::current().id();
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if thread::current().id() == here {
                keep_first(&KEPT, info);
            }
        }));
        let _ = panic::catch_unwind(|| panic!("the first"));
        let _ = panic::catch_unwind(|| panic!("the second"));
        panic::set_hook(previous);
        let kept = KEPT.get().expect("the hook recorded a panic");
        assert!(
            kept.starts_with("the first (") && kept.contains("crash.rs:"),
            "{kept}"
        );
    }
}
