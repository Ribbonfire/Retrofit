//! Replaces one opcode byte of game code while the game runs. The write is a compare-exchange, so the byte changes
//! only if it still holds the value the caller expects, and a flush afterwards serializes every core running the
//! process.
//!
//! This is cross-modifying code. The Intel SDM makes it safe only if every core that may run the code executes a
//! serializing instruction between the write and the run. The new opcode has the same length and operand as the old
//! one, so a core runs either the old instruction or the new one, never a mix; Windows hot-patching relies on the
//! same property when it overwrites a running `mov edi,edi`. `FlushProcessWriteBuffers` interrupts every core running
//! a thread of the process, and an interrupt serializes, so each core runs the new byte from then on.

use std::fmt;
use std::io;
use std::sync::atomic::{AtomicU8, Ordering};

use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Threading::{FlushProcessWriteBuffers, GetCurrentProcess};

use super::memory;

#[derive(Debug)]
pub enum ByteError {
    /// The byte holds another value: another mod changed it, or it is already patched.
    Foreign(u8),
    Protect(io::Error),
}

impl fmt::Display for ByteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Foreign(found) => write!(f, "the byte is {found:#04x}, not the expected one"),
            Self::Protect(error) => {
                write!(f, "the byte's page could not be made writable ({error})")
            }
        }
    }
}

/// Writes `replacement` at `site` if `site` holds `expected`.
///
/// # Safety
/// - `site` points at a mapped byte of code that stays mapped, which nothing else reads or writes as non-atomic Rust
///   memory meanwhile.
/// - `site` is the first byte of an instruction, and the instruction with `replacement` there is as long as with
///   `expected` and takes the same operand.
pub unsafe fn replace(site: *mut u8, expected: u8, replacement: u8) -> Result<(), ByteError> {
    let exchange = || {
        // SAFETY: `site` is mapped, writable inside `with_writable`, and a byte is always aligned. The caller
        // guarantees that nothing accesses it as non-atomic Rust memory meanwhile.
        let byte = unsafe { AtomicU8::from_ptr(site) };
        byte.compare_exchange(expected, replacement, Ordering::SeqCst, Ordering::SeqCst)
    };
    // SAFETY: the caller guarantees the byte is mapped.
    unsafe { memory::with_writable(site.cast_const().cast(), 1, exchange) }
        .map_err(ByteError::Protect)?
        .map_err(ByteError::Foreign)?;
    // SAFETY: an always-valid pseudo handle and the byte just written (on x86-64 the instruction cache follows stores;
    // the flush is what the documentation asks for). `FlushProcessWriteBuffers` takes no arguments.
    unsafe {
        FlushInstructionCache(GetCurrentProcess(), site.cast_const().cast(), 1);
        FlushProcessWriteBuffers();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Arbitrary bytes; nothing executes them.
    const CODE: [u8; 4] = [0x83, 0xfb, 0x74, 0x09];

    #[test]
    fn writes_the_one_byte_over_the_expected_one() {
        let mut code = CODE;
        // SAFETY: a live local array; nothing runs it.
        unsafe { replace(code.as_mut_ptr().wrapping_add(2), 0x74, 0x73) }
            .expect("the site holds the expected byte");
        assert_eq!(code, [0x83, 0xfb, 0x73, 0x09]);
    }

    #[test]
    fn refuses_another_byte_and_leaves_it() {
        let mut code = CODE;
        // SAFETY: a live local array; nothing runs it.
        let refused = unsafe { replace(code.as_mut_ptr().wrapping_add(2), 0x75, 0x73) };
        assert!(
            matches!(refused, Err(ByteError::Foreign(0x74))),
            "{refused:?}"
        );
        assert_eq!(code, CODE);
    }
}
