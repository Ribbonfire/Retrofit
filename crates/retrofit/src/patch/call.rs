//! Retargets `call rel32` instructions in the game's code. A call, or several calls near each other, is pointed at a
//! 14-byte jump published within reach, which goes on to a function of ours. A call is changed only while it still
//! reaches the function discovery found; that function itself stays intact for its other callers.
//!
//! Our function may clobber every volatile register, which the game's callee may not do: link-time code generation
//! lets a caller keep a value in a volatile register across a callee known to leave it alone. No call retargeted here
//! has such a value live after it. Every call site was checked for this by hand on 1.1.0.915, not at run time; a new
//! site or a new game build needs the same check.

use std::fmt;
use std::io;
use std::ptr;

use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use super::memory;
use super::stub::{self, CALL_LEN, PublishError};

const CALL_REL32: u8 = 0xe8;

#[derive(Debug)]
pub enum RetargetError {
    NoSite,
    /// The site holds no `call rel32` (`None`), or one that reaches another address because Retrofit or another mod
    /// already retargeted it.
    Foreign(Option<usize>),
    Publish(PublishError),
    /// The published jump lies beyond the call's reach.
    OutOfReach,
    Protect(io::Error),
}

impl fmt::Display for RetargetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSite => f.write_str("no call site was given"),
            Self::Foreign(None) => f.write_str("the site holds no call"),
            Self::Foreign(Some(reached)) => write!(f, "the call already reaches {reached:#x}"),
            Self::Publish(error) => write!(f, "its jump: {error}"),
            Self::OutOfReach => f.write_str("its jump lies beyond the call's reach"),
            Self::Protect(error) => {
                write!(f, "the calls' code could not be made writable ({error})")
            }
        }
    }
}

/// Returns the target of the `call rel32` at `site`, or `None` if the site holds no such call.
///
/// # Safety
/// `site` points at [`CALL_LEN`] mapped bytes.
pub unsafe fn reached_from(site: *const u8) -> Option<usize> {
    // SAFETY: the caller guarantees `CALL_LEN` mapped bytes at `site`; the read needs no alignment.
    let code = unsafe { ptr::read_unaligned(site.cast::<[u8; CALL_LEN]>()) };
    let [CALL_REL32, displacement @ ..] = code else {
        return None;
    };
    (site as usize + CALL_LEN).checked_add_signed(i32::from_le_bytes(displacement) as isize)
}

/// Points the `call rel32` at `site`, which must reach `expected`, at `target` through a published jump. If the site
/// then cannot be written, the jump stays unused: published code is never freed.
///
/// # Safety
/// - `site` points at [`CALL_LEN`] bytes of a loaded image's code that stays loaded.
/// - No thread runs or reads the call while its displacement is written, since the four bytes are not written in one
///   atomic step. Retrofit patches code only during process attach, before the exe's entry point has started the
///   game's threads (see `late_load`).
/// - `target` takes the arguments of the function at `expected` in the same calling convention, and returns as it
///   does.
pub unsafe fn retarget(site: *mut u8, expected: usize, target: usize) -> Result<(), RetargetError> {
    // SAFETY: forwarded from the caller; one site meets the same contract.
    unsafe { retarget_all(&[site], expected, target) }
}

/// Points every `call rel32` in `sites`, each of which must reach `expected`, at `target` through one published jump
/// within the first site's reach. Either every site is retargeted or none is: nothing is written unless each site
/// holds such a call, reaches the jump, and lies in one span of pages that can be made writable at once.
///
/// # Safety
/// As for [`retarget`], for every site.
pub unsafe fn retarget_all(
    sites: &[*mut u8],
    expected: usize,
    target: usize,
) -> Result<(), RetargetError> {
    let &[first, ..] = sites else {
        return Err(RetargetError::NoSite);
    };
    for &site in sites {
        // SAFETY: the caller guarantees `CALL_LEN` mapped bytes at every site.
        let reached = unsafe { reached_from(site) };
        if reached != Some(expected) {
            return Err(RetargetError::Foreign(reached));
        }
    }
    // SAFETY: the caller guarantees the sites lie in a loaded image's code, and each was just checked to be a call.
    let start =
        unsafe { stub::publish_jump(first as usize, target) }.map_err(RetargetError::Publish)?;
    let displacements = sites
        .iter()
        .map(|&site| i32::try_from(start as i64 - (site as usize + CALL_LEN) as i64))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| RetargetError::OutOfReach)?;
    let first_byte = sites.iter().map(|&site| site as usize + 1).min();
    let end = sites.iter().map(|&site| site as usize + CALL_LEN).max();
    let (Some(first_byte), Some(end)) = (first_byte, end) else {
        return Err(RetargetError::NoSite);
    };
    let span = end - first_byte;
    let write = || {
        for (&site, displacement) in sites.iter().zip(&displacements) {
            // SAFETY: the displacement's four bytes lie inside a checked call and inside the span `with_writable`
            // made writable; the caller guarantees no thread runs or reads them.
            unsafe {
                ptr::copy_nonoverlapping(
                    displacement.to_le_bytes().as_ptr(),
                    site.wrapping_add(1),
                    4,
                );
            }
        }
    };
    // SAFETY: the caller guarantees every site is mapped, and the code between them belongs to the same image.
    unsafe { memory::with_writable(first_byte as *const _, span, write) }
        .map_err(RetargetError::Protect)?;
    // SAFETY: an always-valid pseudo handle and the span just written. As in `code::write_jump`, on x86-64 the flush
    // is what the documentation requires, not what makes the new code visible.
    unsafe { FlushInstructionCache(GetCurrentProcess(), first_byte as *const _, span) };
    Ok(())
}

#[cfg(test)]
mod tests;
