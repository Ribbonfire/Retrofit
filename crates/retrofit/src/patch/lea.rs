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

/// One `lea` to retarget: the instruction at `site`, which must load `expected`, will load `target`.
#[derive(Clone, Copy)]
pub struct Load {
    pub site: *mut u8,
    pub expected: usize,
    pub target: usize,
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
    let load = Load {
        site,
        expected,
        target,
    };
    // SAFETY: the caller's contract.
    unsafe { retarget_all(&[load]) }
}

/// Retargets every `lea` in `loads` the way [`retarget`] does, or none of them. Nothing is written unless each one
/// loads its expected address, can reach its jump, and they all lie in one span of pages that can be made writable at
/// once.
///
/// # Safety
/// As for [`retarget`], for every load. All of them are in one loaded image.
pub unsafe fn retarget_all(loads: &[Load]) -> Result<(), RetargetError> {
    for load in loads {
        // SAFETY: the caller's contract.
        let code = unsafe { ptr::read_unaligned(load.site.cast::<[u8; LEA_LEN]>()) };
        let found = taken(&code, load.site as usize);
        if found != Some(load.expected) {
            return Err(RetargetError::Foreign(found));
        }
    }
    let mut writes = Vec::with_capacity(loads.len());
    for load in loads {
        // SAFETY: the caller guarantees the site lies in a loaded image's code, and whoever loads the address calls it.
        // A `lea`'s displacement reaches as far as a call's.
        let start = unsafe { stub::publish_jump(load.site as usize, load.target) }
            .map_err(RetargetError::Publish)?;
        let displacement = i32::try_from(start as i64 - (load.site as usize + LEA_LEN) as i64)
            .map_err(|_| RetargetError::OutOfReach)?;
        writes.push((load.site.wrapping_add(DISPLACEMENT_AT), displacement));
    }
    let places = || writes.iter().map(|&(at, _)| at as usize);
    let (Some(first), Some(last)) = (places().min(), places().max()) else {
        return Ok(());
    };
    let span = last + 4 - first;
    let write = || {
        for &(at, displacement) in &writes {
            // SAFETY: the displacement's four bytes, inside a checked `lea` and in the span `with_writable` made
            // writable. The caller guarantees no thread runs or reads them.
            unsafe { ptr::copy_nonoverlapping(displacement.to_le_bytes().as_ptr(), at, 4) };
        }
    };
    // SAFETY: every site is mapped (the caller's contract), and so is the code between them in the same image.
    unsafe { memory::with_writable(first as *const _, span, write) }
        .map_err(RetargetError::Protect)?;
    // SAFETY: an always-valid pseudo handle and the span just written. As in `code::write_jump`, on x86-64 the flush is
    // what the documentation requires, not what makes the new code visible.
    unsafe { FlushInstructionCache(GetCurrentProcess(), first as *const _, span) };
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::UnsafeCell;

    use super::*;
    use crate::patch::code::{self, JUMP_LEN};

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

    /// Bytes in this image that no thread runs: two `lea`s with filler between them.
    struct Code(UnsafeCell<[u8; 64]>);

    // SAFETY: each instance is used by a single test.
    unsafe impl Sync for Code {}

    impl Code {
        const LOADS: [usize; 2] = [3, 40];

        fn with(&self, taken: [usize; 2]) {
            let base = self.0.get().cast::<u8>();
            for (at, address) in Self::LOADS.into_iter().zip(taken) {
                let site = base.wrapping_add(at);
                let displacement = address as i64 - (site as usize + LEA_LEN) as i64;
                let displacement = i32::try_from(displacement).expect("in one image");
                // SAFETY: inside the bytes, which only this test uses.
                unsafe {
                    site.cast::<[u8; LEA_LEN]>()
                        .write(lea(0x48, 0x15, displacement))
                };
            }
        }

        fn takes(&self) -> [Option<usize>; 2] {
            Self::LOADS.map(|at| {
                let site = self.0.get().cast::<u8>().wrapping_add(at);
                // SAFETY: as above.
                taken(
                    &unsafe { site.cast::<[u8; LEA_LEN]>().read() },
                    site as usize,
                )
            })
        }

        fn loads(&self, expected: [usize; 2], target: [usize; 2]) -> [Load; 2] {
            std::array::from_fn(|one| Load {
                site: self.0.get().cast::<u8>().wrapping_add(Self::LOADS[one]),
                expected: expected[one],
                target: target[one],
            })
        }
    }

    #[test]
    fn two_loads_go_together_or_not_at_all() {
        static CODE: Code = Code(UnsafeCell::new([0x90; 64]));
        static TAKEN: [u8; 2] = [0; 2];
        let [first, second] = [0, 1].map(|at| &raw const TAKEN[at] as usize);
        let target = [0x1000, 0x2000];
        CODE.with([first, second]);
        // SAFETY: bytes that nothing runs, here and below.
        let refused = unsafe { retarget_all(&CODE.loads([first, second + 1], target)) };
        assert!(
            matches!(refused, Err(RetargetError::Foreign(Some(found))) if found == second),
            "{refused:?}"
        );
        assert_eq!(CODE.takes(), [Some(first), Some(second)]);
        // SAFETY: as above.
        unsafe { retarget_all(&CODE.loads([first, second], target)) }.expect("retargeted");
        for (jump, target) in CODE.takes().into_iter().zip(target) {
            let jump = jump.expect("still a load") as *const u8;
            // SAFETY: the published jump's bytes.
            let bytes = unsafe { std::slice::from_raw_parts(jump, JUMP_LEN) };
            assert_eq!(bytes, code::jump_to(target));
        }
        // SAFETY: as above.
        let between = unsafe { CODE.0.get().read() };
        assert!(between[10..40].iter().all(|&byte| byte == 0x90));
    }
}
