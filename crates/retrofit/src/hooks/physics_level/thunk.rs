//! The machine code both drop sites jump to.
//!
//! Each site is a point where the game has the level in a register (for the world's read, only after a load that the
//! stub repeats). The stub runs the game's own test for Advanced and Advanced (Fast), counts, and at either level with
//! the hold on takes the game's own path for any other level:
//!
//! ```text
//!             <the site's load of the level, if any>
//!             cmp r32, 8
//!             je advanced
//!             cmp r32, 0xb
//!             jne skip
//! advanced:   mov rax, hung              ; an Advanced level, with the world's hung flag set
//!             lock inc qword [rax]
//! (world)     mov rax, ring              ; the step's ring of four step times, its count and its flag, at rbx
//!             mov rcx, [rbx + 0]         ; three qwords, each copied whole
//!             mov [rax + 0], rcx
//!             ...
//!             mov rax, keep
//!             cmp byte [rax], 0
//!             jne held
//!             <the load again>           ; the level, which rax held in the world's step
//!             jmp qword [rip + 0]        ; to the drop, with every register as the game left it
//!             dq drop
//! held:       mov rax, held_count
//!             lock inc qword [rax]
//! skip:       mov rax, skip
//!             jmp rax
//! ```
//!
//! It runs on the game's frame at the site's rsp and does not touch the stack, so the game's own unwind data covers
//! it. rax (and rcx in the world's step) is free at both sites and both skip targets, and the drop paths read rax
//! only as the level the stub reloads. No flag is read at any target before it is written (checked against the
//! 1.1.0.915 disassembly).

use crate::game::build::{ADVANCED_LEVELS, LevelCheck};
use crate::patch::assembler::{CMP_BYTE_AT_RAX_0, Code, JE_REL32, JNE_REL32};

const LOCK_INC_QWORD_AT_RAX: [u8; 4] = [0xf0, 0x48, 0xff, 0x00];
const MOV_RCX_FROM_RBX_DISP8: [u8; 3] = [0x48, 0x8b, 0x4b];
const MOV_RCX_TO_RAX_DISP8: [u8; 3] = [0x48, 0x89, 0x48];
/// `cmp r32, imm8`; the register is ORed into the ModRM byte.
const CMP_R32_IMM8: [u8; 2] = [0x83, 0xf8];
/// The step's ring of four f32 step times, then its u32 step count and its hung flag: three qwords.
pub const RING_QWORDS: usize = 3;

/// Addresses the stub jumps to, reads and counts into.
#[derive(Clone, Copy, Debug)]
pub struct Targets {
    pub drop: usize,
    pub skip: usize,
    /// One byte; nonzero holds the level at Advanced.
    pub keep: usize,
    /// u64 counters, each bumped with one `lock inc`: drops the game asked for, and how many of them were held.
    pub hung: usize,
    pub held: usize,
    /// Where each hung step's ring (`RING_QWORDS` at rbx) is copied. Only the world's step has one.
    pub ring: Option<usize>,
}

/// Assembles the stub for a drop site with the given `check`.
pub fn assemble(check: LevelCheck<'_>, targets: Targets) -> Vec<u8> {
    let [advanced, advanced_fast] = ADVANCED_LEVELS;
    let compare = |code: &mut Code, level: u8| {
        code.bytes(&[CMP_R32_IMM8[0], CMP_R32_IMM8[1] | check.register, level]);
    };
    let mut code = Code::default();
    code.bytes(check.load);
    compare(&mut code, advanced);
    let to_advanced = code.branch(JE_REL32);
    compare(&mut code, advanced_fast);
    let to_skip = code.branch(JNE_REL32);
    code.land(to_advanced);
    bump(&mut code, targets.hung);
    if let Some(ring) = targets.ring {
        code.load_rax(ring);
        for offset in (0..RING_QWORDS as u8).map(|qword| qword * 8) {
            code.bytes(&MOV_RCX_FROM_RBX_DISP8);
            code.bytes(&[offset]);
            code.bytes(&MOV_RCX_TO_RAX_DISP8);
            code.bytes(&[offset]);
        }
    }
    code.load_rax(targets.keep);
    code.bytes(&CMP_BYTE_AT_RAX_0);
    let to_held = code.branch(JNE_REL32);
    code.bytes(check.load);
    code.jump_keeping_registers(targets.drop);
    code.land(to_held);
    bump(&mut code, targets.held);
    code.land(to_skip);
    code.jump(targets.skip);
    code.finish()
}

fn bump(code: &mut Code, counter: usize) {
    code.load_rax(counter);
    code.bytes(&LOCK_INC_QWORD_AT_RAX);
}
