//! The machine code WorldData's load jumps to instead of its four size checks (`SizeChecks`). While the flag is set it
//! checks the bounds against 256 cells a side; once the flag is cleared it runs the game's own checks:
//!
//! ```text
//!             mov rax, wide
//!             cmp byte [rax], 0
//!             <the game's load of the least x into eax>
//!             je game
//!             cmp eax, -128
//!             jl refuse
//!             cmp r13d, -128
//!             jl refuse
//!             cmp r12d, 128
//!             jg refuse
//!             cmp r15d, 128
//!             jg refuse
//!             jmp [resume]
//! game:       <the game's compares, each with its jl or jg to refuse>
//!             jmp [resume]
//! refuse:     jmp [the game's refusal]
//! ```
//!
//! It runs on the game's frame and does not move the stack. rax and the flags are free at the site, whose first
//! instruction loads eax, and at the resume point, whose first instruction writes rax and which writes the flags
//! before reading them. The refusal reads eax, r12d, r13d and r15d as the game's checks leave them, and no flags. The
//! load's digest pins all of this.

use std::ops::Range;

use crate::game::build::{JG_REL32, JL_REL32, MOST_CELLS, SizeChecks};
use crate::hooks::InstallError;
use crate::patch::assembler::{CMP_BYTE_AT_RAX_0, Code, JE_REL32};
use crate::patch::code::{self, jump_to};
use crate::patch::stub::{self, Frame, JumpedFrom};

/// The same registers as the game's compares, which `SizeChecks` pins: eax and r13d against an imm8, which can hold
/// -128; r12d and r15d against an imm32, since 128 does not fit in one byte.
const CMP_EAX_IMM8: [u8; 2] = [0x83, 0xf8];
const CMP_R13D_IMM8: [u8; 3] = [0x41, 0x83, 0xfd];
const CMP_R12D_IMM32: [u8; 3] = [0x41, 0x81, 0xfc];
const CMP_R15D_IMM32: [u8; 3] = [0x41, 0x81, 0xff];
const HALF: i32 = MOST_CELLS / 2;

/// The addresses of the code's flag and of the places it continues to.
#[derive(Clone, Copy, Debug)]
pub struct Targets {
    /// One byte: nonzero checks against 256 cells, zero runs the game's checks.
    pub wide: usize,
    pub resume: usize,
    pub refuse: usize,
}

/// Publishes the code for `checks`, points the site at it and returns the code. If the site then refuses the jump,
/// the published code stays unused: published code is never freed.
///
/// # Safety
/// `site` holds `expected`, the checks' bytes, in a loaded image's code that stays loaded; no branch lands inside them
/// except at `site`, and no thread runs them meanwhile (`code::write_jump`); `targets` belong to these checks.
pub unsafe fn replace(
    site: usize,
    expected: &[u8],
    checks: SizeChecks<'_>,
    targets: Targets,
) -> Result<Range<usize>, InstallError> {
    let code = assemble(checks, targets);
    let frames = [Frame {
        range: 0..code.len(),
        allocation: None,
    }];
    // SAFETY: the caller's contract; the code does not move the stack, so it runs on the site's rsp throughout.
    let start = unsafe { stub::publish(&code, &frames, JumpedFrom::Body(site)) }
        .map_err(InstallError::at("the size checks' code"))?;
    // SAFETY: the caller's contract; the code expects exactly the site's registers and stack.
    unsafe { code::write_jump(site as *mut u8, expected, start) }
        .map_err(InstallError::at("the size checks' jump"))?;
    Ok(start..start + code.len())
}

fn assemble(checks: SizeChecks<'_>, targets: Targets) -> Vec<u8> {
    let mut code = Code::default();
    code.load_rax(targets.wide);
    code.bytes(&CMP_BYTE_AT_RAX_0);
    code.bytes(checks.load);
    let to_game = code.branch(JE_REL32);
    let least = (-HALF) as i8 as u8;
    code.bytes(&CMP_EAX_IMM8);
    code.bytes(&[least]);
    // Every branch to the game's refusal lands on a single jump at the end.
    let mut refusals = vec![code.branch(JL_REL32)];
    code.bytes(&CMP_R13D_IMM8);
    code.bytes(&[least]);
    refusals.push(code.branch(JL_REL32));
    for compare in [CMP_R12D_IMM32, CMP_R15D_IMM32] {
        code.bytes(&compare);
        code.bytes(&HALF.to_le_bytes());
        refusals.push(code.branch(JG_REL32));
    }
    code.bytes(&jump_to(targets.resume));
    code.land(to_game);
    for (compare, branch) in checks
        .compares
        .iter()
        .zip([JL_REL32, JL_REL32, JG_REL32, JG_REL32])
    {
        code.bytes(compare);
        refusals.push(code.branch(branch));
    }
    code.bytes(&jump_to(targets.resume));
    for refusal in refusals {
        code.land(refusal);
    }
    code.bytes(&jump_to(targets.refuse));
    code.finish()
}

#[cfg(test)]
mod tests;
