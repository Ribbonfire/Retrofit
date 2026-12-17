//! Writes jumps over game code: a 14-byte absolute jump, or a 5-byte relative one when the target is within reach.
//! A site is written only while it still holds the bytes discovery read there at startup, so a site another mod has
//! changed since is refused.

use std::fmt;
use std::io;
use std::ptr;
use std::slice;

use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use super::memory;

/// `jmp qword ptr [rip+0]` with the target in the eight bytes after it: reaches any address and changes no register.
pub const JUMP_LEN: usize = 14;
const JUMP_THROUGH_NEXT_QWORD: [u8; 6] = [0xff, 0x25, 0x00, 0x00, 0x00, 0x00];
/// `jmp rel32`, which reaches 2 GB either way from the end of the instruction.
pub const NEAR_JUMP_LEN: usize = 5;
const JMP_REL32: u8 = 0xe9;
/// Fills the rest of the site after a near jump. Nothing should land there, and anything that does traps at once.
const INT3: u8 = 0xcc;

pub fn jump_to(target: usize) -> [u8; JUMP_LEN] {
    let mut code = [0; JUMP_LEN];
    code[..6].copy_from_slice(&JUMP_THROUGH_NEXT_QWORD);
    code[6..].copy_from_slice(&(target as u64).to_le_bytes());
    code
}

/// Returns the target of the jump at the start of `code`, if it is one built by `jump_to`.
pub fn jump_target(code: &[u8]) -> Option<usize> {
    let target = code
        .strip_prefix(&JUMP_THROUGH_NEXT_QWORD)?
        .first_chunk::<8>()?;
    usize::try_from(u64::from_le_bytes(*target)).ok()
}

// Returns the target of the `jmp rel32` at the start of `code`, which lies at `site`, if there is one.
fn near_jump_target(site: usize, code: &[u8]) -> Option<usize> {
    let [JMP_REL32, displacement @ ..] = code.first_chunk::<NEAR_JUMP_LEN>()? else {
        return None;
    };
    (site + NEAR_JUMP_LEN).checked_add_signed(i32::from_le_bytes(*displacement) as isize)
}

#[derive(Debug)]
pub enum PatchError {
    /// Fewer expected bytes than the jump is long, so it would overwrite bytes nobody checked.
    ShortSite,
    /// The site already starts with a jump, written by Retrofit or another mod.
    AlreadyJumps(usize),
    /// The site holds other bytes than expected.
    Foreign,
    /// The target is more than 2 GB away, out of a near jump's reach.
    OutOfReach,
    Protect(io::Error),
}

impl fmt::Display for PatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ShortSite => write!(
                f,
                "the site's expected bytes are shorter than the {JUMP_LEN}-byte jump"
            ),
            Self::AlreadyJumps(target) => write!(f, "the site already jumps to {target:#x}"),
            Self::Foreign => f.write_str("the site holds other bytes than expected"),
            Self::OutOfReach => f.write_str("the target lies beyond a near jump's reach"),
            Self::Protect(error) => {
                write!(f, "the site's page could not be made writable ({error})")
            }
        }
    }
}

/// Writes a jump to `target` over the first [`JUMP_LEN`] bytes at `site`, if `site` holds `expected`.
///
/// # Safety
/// - `site` points at `expected.len()` mapped bytes of code that stay mapped.
/// - No thread runs or reads the site's bytes while they are written, since the 14 bytes are not written in one
///   atomic step. Retrofit writes jumps only during process attach, before the exe's entry point has started the
///   game's threads (see `late_load`); later patches change a single opcode byte (`patch::byte`).
/// - Nothing jumps into the overwritten bytes, and `target` expects exactly the registers and stack the game has
///   at `site`.
pub unsafe fn write_jump(site: *mut u8, expected: &[u8], target: usize) -> Result<(), PatchError> {
    if expected.len() < JUMP_LEN {
        return Err(PatchError::ShortSite);
    }
    // SAFETY: the caller guarantees `expected.len()` mapped bytes at `site` that nothing writes meanwhile.
    let current = unsafe { slice::from_raw_parts(site.cast_const(), expected.len()) };
    if current != expected {
        return Err(jump_target(current).map_or(PatchError::Foreign, PatchError::AlreadyJumps));
    }
    let jump = jump_to(target);
    // SAFETY: the first `JUMP_LEN` of the bytes checked above, writable inside `with_writable`; no thread runs them.
    let write = || unsafe { ptr::copy_nonoverlapping(jump.as_ptr(), site, JUMP_LEN) };
    // SAFETY: the caller guarantees the site is mapped.
    unsafe { memory::with_writable(site.cast_const().cast(), JUMP_LEN, write) }
        .map_err(PatchError::Protect)?;
    // SAFETY: an always-valid pseudo handle and the bytes just written. On x86-64 the instruction cache follows
    // stores, so a failed flush cannot leave stale code; the call is there because the documentation requires it.
    unsafe { FlushInstructionCache(GetCurrentProcess(), site.cast_const().cast(), JUMP_LEN) };
    Ok(())
}

/// Writes a `jmp rel32` to `target` over the first [`NEAR_JUMP_LEN`] bytes at `site` and fills the rest of `expected`
/// with `int3`, if `site` holds `expected` and `target` is within the jump's reach.
///
/// # Safety
/// As for [`write_jump`]: `site` points at `expected.len()` mapped bytes of code that stay mapped, no thread runs or
/// reads them meanwhile, nothing jumps into them except at `site`, and `target` expects the game's registers and
/// stack at `site`.
pub unsafe fn write_near_jump(
    site: *mut u8,
    expected: &[u8],
    target: usize,
) -> Result<(), PatchError> {
    if expected.len() < NEAR_JUMP_LEN {
        return Err(PatchError::ShortSite);
    }
    // SAFETY: the caller guarantees `expected.len()` mapped bytes at `site` that nothing writes meanwhile.
    let current = unsafe { slice::from_raw_parts(site.cast_const(), expected.len()) };
    if current != expected {
        let jumps = jump_target(current).or_else(|| near_jump_target(site as usize, current));
        return Err(jumps.map_or(PatchError::Foreign, PatchError::AlreadyJumps));
    }
    let displacement = (target as i64)
        .checked_sub((site as usize + NEAR_JUMP_LEN) as i64)
        .and_then(|delta| i32::try_from(delta).ok())
        .ok_or(PatchError::OutOfReach)?;
    let mut code = vec![INT3; expected.len()];
    code[0] = JMP_REL32;
    code[1..NEAR_JUMP_LEN].copy_from_slice(&displacement.to_le_bytes());
    // SAFETY: the bytes checked above, writable inside `with_writable`; no thread runs them.
    let write = || unsafe { ptr::copy_nonoverlapping(code.as_ptr(), site, code.len()) };
    // SAFETY: the caller guarantees the site is mapped.
    unsafe { memory::with_writable(site.cast_const().cast(), code.len(), write) }
        .map_err(PatchError::Protect)?;
    // SAFETY: as in `write_jump`.
    unsafe { FlushInstructionCache(GetCurrentProcess(), site.cast_const().cast(), code.len()) };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_near_jump_reaches_its_target_and_traps_the_rest_of_the_site() {
        let mut code = SITE;
        let site = code.as_mut_ptr();
        let target = site as usize + 0x1000;
        // SAFETY: a live local array; nothing runs it.
        unsafe { write_near_jump(site, &SITE[..8], target) }
            .expect("the site holds the expected bytes");
        assert_eq!(code[0], JMP_REL32);
        assert_eq!(near_jump_target(site as usize, &code), Some(target));
        assert_eq!(code[NEAR_JUMP_LEN..8], [INT3; 3]);
        assert_eq!(code[8..], SITE[8..]);

        // SAFETY: as above.
        let again = unsafe { write_near_jump(code.as_mut_ptr(), &SITE[..8], target + 1) };
        assert!(
            matches!(again, Err(PatchError::AlreadyJumps(found)) if found == target),
            "{again:?}"
        );
    }

    #[test]
    fn a_near_jump_refuses_a_far_target_a_short_site_and_other_bytes() {
        let mut code = SITE;
        let site = code.as_mut_ptr();
        let before = code;
        let far = (site as usize).wrapping_add(3 << 30);
        // SAFETY: a live local array; nothing runs it.
        let out = unsafe { write_near_jump(site, &SITE[..8], far) };
        assert!(matches!(out, Err(PatchError::OutOfReach)), "{out:?}");
        // SAFETY: as above.
        let short = unsafe { write_near_jump(site, &SITE[..NEAR_JUMP_LEN - 1], site as usize) };
        assert!(matches!(short, Err(PatchError::ShortSite)), "{short:?}");
        code[1] ^= 1;
        let changed = code;
        // SAFETY: as above.
        let foreign = unsafe { write_near_jump(code.as_mut_ptr(), &SITE[..8], site as usize) };
        assert!(matches!(foreign, Err(PatchError::Foreign)), "{foreign:?}");
        assert_eq!(code, changed);
        assert_ne!(changed, before);
    }

    // Arbitrary bytes that are not a jump; nothing executes them.
    const SITE: [u8; 16] = *b"a site to patch.";

    #[test]
    fn the_jump_holds_its_target_after_the_indirect_jump() {
        let code = jump_to(0x1122_3344_5566_7788);
        assert_eq!(
            code,
            [
                0xff, 0x25, 0, 0, 0, 0, 0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11
            ]
        );
        assert_eq!(jump_target(&code), Some(0x1122_3344_5566_7788));
        assert_eq!(jump_target(&SITE), None);
        assert_eq!(jump_target(&code[..JUMP_LEN - 1]), None);
    }

    #[test]
    fn writes_over_the_expected_bytes_only_and_refuses_a_second_patch() {
        let mut code = SITE;
        let site = code.as_mut_ptr();
        // SAFETY: a live local array; nothing runs it.
        unsafe { write_jump(site, &SITE[..JUMP_LEN], 0xabcd) }
            .expect("the site holds the expected bytes");
        assert_eq!(code[..JUMP_LEN], jump_to(0xabcd));
        assert_eq!(code[JUMP_LEN..], SITE[JUMP_LEN..]);

        // SAFETY: as above.
        let again = unsafe { write_jump(code.as_mut_ptr(), &SITE[..JUMP_LEN], 0xef01) };
        assert!(
            matches!(again, Err(PatchError::AlreadyJumps(0xabcd))),
            "{again:?}"
        );
        assert_eq!(code[..JUMP_LEN], jump_to(0xabcd));
    }

    #[test]
    fn refuses_other_bytes_and_a_site_shorter_than_the_jump() {
        let mut code = SITE;
        code[3] ^= 1;
        let before = code;
        // SAFETY: a live local array; nothing runs it.
        let foreign = unsafe { write_jump(code.as_mut_ptr(), &SITE[..JUMP_LEN], 0xabcd) };
        assert!(matches!(foreign, Err(PatchError::Foreign)), "{foreign:?}");
        // SAFETY: as above.
        let short = unsafe { write_jump(code.as_mut_ptr(), &before[..JUMP_LEN - 1], 0xabcd) };
        assert!(matches!(short, Err(PatchError::ShortSite)), "{short:?}");
        assert_eq!(code, before);
    }
}
