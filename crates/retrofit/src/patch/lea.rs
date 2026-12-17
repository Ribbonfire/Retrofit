//! Retargets a function address the game loads with `lea r64, [rip + disp32]` to hand a function to a callback (a
//! MyGUI delegate, for example). The `lea` is pointed at a 14-byte jump published within its reach, which goes on to a
//! function of ours, and only while it still loads the function discovery found. Whoever calls the callback then
//! enters the jump as a call would, with the return address on top of the stack.

use std::fmt;
use std::io;
use std::ptr;

use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use super::memory;
use super::stub::{self, PublishError};

/// `lea r64, [rip + disp32]`: REX.W (with or without REX.R), the opcode, a ModRM of mod 00 and r/m 101, the
/// displacement.
pub const LEA_LEN: usize = 7;
const DISPLACEMENT_AT: usize = 3;

#[derive(Debug)]
pub enum RetargetError {
    /// The site holds no `lea r64, [rip + disp32]` (`None`), or one that loads another address because Retrofit or
    /// another mod already retargeted it.
    Foreign(Option<usize>),
    Publish(PublishError),
    /// The published jump lies beyond the displacement's reach.
    OutOfReach,
    Protect(io::Error),
}

impl fmt::Display for RetargetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Foreign(None) => f.write_str("the site holds no address load"),
            Self::Foreign(Some(taken)) => write!(f, "the site already takes {taken:#x}"),
            Self::Publish(error) => write!(f, "its jump: {error}"),
            Self::OutOfReach => f.write_str("its jump lies beyond the load's reach"),
            Self::Protect(error) => {
                write!(f, "the load's code could not be made writable ({error})")
            }
        }
    }
}

/// Returns the address `code` loads if it is a `lea r64, [rip + disp32]` placed at `site`.
pub fn taken(code: &[u8; LEA_LEN], site: usize) -> Option<usize> {
    let [rex, 0x8d, modrm, displacement @ ..] = *code else {
        return None;
    };
    let rip_relative = rex & 0xfb == 0x48 && modrm & 0xc7 == 0x05;
    rip_relative
        .then(|| (site + LEA_LEN).checked_add_signed(i32::from_le_bytes(displacement) as isize))
        .flatten()
}

/// Points the `lea` at `site`, which must load `expected`, at `target` through a published jump. If the site then
/// cannot be written, the jump stays unused: published code is never freed.
///
/// # Safety
/// - `site` points at [`LEA_LEN`] bytes of a loaded image's code that stays loaded.
/// - No thread runs the `lea` while its displacement is written. Retrofit patches code only during process attach,
///   before the exe's entry point has started the game's threads (see `late_load`).
/// - Whoever calls the address the `lea` loads can call `target` the same way: same arguments, same calling
///   convention, same return.
pub unsafe fn retarget(site: *mut u8, expected: usize, target: usize) -> Result<(), RetargetError> {
    // SAFETY: the caller guarantees `LEA_LEN` mapped bytes at `site`; the read needs no alignment.
    let code = unsafe { ptr::read_unaligned(site.cast::<[u8; LEA_LEN]>()) };
    let found = taken(&code, site as usize);
    if found != Some(expected) {
        return Err(RetargetError::Foreign(found));
    }
    // SAFETY: the caller guarantees the site lies in a loaded image's code, and whoever loads the address enters it
    // with a call. A `lea`'s displacement reaches as far as a call's, so call reach is the right bound.
    let start =
        unsafe { stub::publish_jump(site as usize, target) }.map_err(RetargetError::Publish)?;
    let displacement = i32::try_from(start as i64 - (site as usize + LEA_LEN) as i64)
        .map_err(|_| RetargetError::OutOfReach)?;
    let at = site.wrapping_add(DISPLACEMENT_AT);
    let write = || {
        // SAFETY: the displacement's four bytes, inside the checked `lea` that `with_writable` made writable; the
        // caller guarantees no thread runs or reads them.
        unsafe { ptr::copy_nonoverlapping(displacement.to_le_bytes().as_ptr(), at, 4) };
    };
    // SAFETY: the caller guarantees the four bytes are mapped.
    unsafe { memory::with_writable(at as *const _, 4, write) }.map_err(RetargetError::Protect)?;
    // SAFETY: an always-valid pseudo handle and the bytes just written. As in `code::write_jump`, on x86-64 the flush
    // is what the documentation requires, not what makes the new code visible.
    unsafe { FlushInstructionCache(GetCurrentProcess(), at as *const _, 4) };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE: usize = 0x1_4028_cee0;

    fn lea(rex: u8, modrm: u8, displacement: i32) -> [u8; LEA_LEN] {
        let [a, b, c, d] = displacement.to_le_bytes();
        [rex, 0x8d, modrm, a, b, c, d]
    }

    #[test]
    fn a_rip_relative_lea_takes_the_address_after_itself_plus_its_displacement() {
        // `lea rdx, [rip + 0x4409]`, as the game loads its tile draw function.
        assert_eq!(taken(&lea(0x48, 0x15, 0x4409), SITE), Some(0x1_4029_12f0));
        // `lea r8, [rip - 0x10]`: REX.R names r8 to r15.
        assert_eq!(
            taken(&lea(0x4c, 0x05, -0x10), SITE),
            Some(SITE + LEA_LEN - 0x10)
        );
    }

    #[test]
    fn any_other_instruction_takes_nothing() {
        // No REX.W, a base other than rip, a register base with a disp8, another opcode.
        assert_eq!(taken(&lea(0x40, 0x15, 0x4409), SITE), None);
        assert_eq!(taken(&lea(0x48, 0x14, 0x4409), SITE), None);
        assert_eq!(taken(&lea(0x48, 0x55, 0x4409), SITE), None);
        let mut mov = lea(0x48, 0x15, 0x4409);
        mov[1] = 0x8b;
        assert_eq!(taken(&mov, SITE), None);
    }
}
