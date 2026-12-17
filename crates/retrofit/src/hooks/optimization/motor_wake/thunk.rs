//! The machine code `btCollisionObject::activate`'s entry jumps to.
//!
//! activate is called from all over the game. The stub tells the joint motors' three wakes from every other call by
//! the return address the call left on top of the stack, so any other caller costs three compares and then runs
//! activate's own bytes, copied into the stub, with no Rust call.
//!
//! A motor wake calls the decision with the wake's kind, the joint and its hinge, then either returns at once (the
//! wake is dropped) or runs the copy. The joint and hinge are the wake's caller's own registers, which reach the stub
//! untouched: rdi and rbx in RotationalJoint::vf27, rbx in PistonJoint::vf27.
//!
//! activate writes no register except rax, and the game is compiled with link-time code generation, so a caller may
//! keep a value in any other register across the call. The stub writes only rax before the copy; on a motor wake it
//! preserves the three argument registers, and `decide` preserves the rest (`patch::keep`).
//!
//! The stub stands in for activate, a leaf function: it is entered by the caller's call, with rsp 8 below 16-aligned,
//! and leaves by `ret` (`JumpedFrom::LeafEntry`).
//!
//! ```text
//! frame 0     mov rax, bearing_a_return
//!             cmp [rsp], rax
//!             mov eax, BEARING_A         ; does not touch the flags
//!             je motor
//!             ... the same for bearing_b
//!             mov rax, piston_return
//!             cmp [rsp], rax
//!             mov eax, PISTON
//!             jne copy
//! frame 1     sub rsp, 0x38              ; the callee's home space and the three arguments; rsp 16-aligned
//! (motor)     mov [rsp + 0x20], rcx
//!             mov [rsp + 0x28], rdx
//!             mov [rsp + 0x30], r8
//!             mov ecx, eax
//!             mov rdx, rdi
//!             mov r8, rbx
//!             cmp eax, PISTON
//!             jne ask
//!             mov rdx, rbx
//!             xor r8d, r8d
//! ask:        mov rax, decide
//!             call rax
//!             mov rcx, [rsp + 0x20]
//!             mov rdx, [rsp + 0x28]
//!             mov r8, [rsp + 0x30]
//!             add rsp, 0x38
//! frame 2     test al, al
//!             je copy
//!             ret                        ; dropped
//! copy:       <activate's bytes>         ; ends with ret
//! ```

use crate::patch::assembler::{Code, JE_REL32, JNE_REL32, RET, TEST_AL_AL};
use crate::patch::stub::{Allocation, Frame};

const CMP_AT_RSP_RAX: [u8; 4] = [0x48, 0x39, 0x04, 0x24];
const MOV_EAX_IMM32: u8 = 0xb8;
const SAVE_RCX: [u8; 5] = [0x48, 0x89, 0x4c, 0x24, 0x20];
const SAVE_RDX: [u8; 5] = [0x48, 0x89, 0x54, 0x24, 0x28];
const SAVE_R8: [u8; 5] = [0x4c, 0x89, 0x44, 0x24, 0x30];
const LOAD_RCX: [u8; 5] = [0x48, 0x8b, 0x4c, 0x24, 0x20];
const LOAD_RDX: [u8; 5] = [0x48, 0x8b, 0x54, 0x24, 0x28];
const LOAD_R8: [u8; 5] = [0x4c, 0x8b, 0x44, 0x24, 0x30];
const MOV_ECX_EAX: [u8; 2] = [0x89, 0xc1];
const MOV_RDX_RDI: [u8; 3] = [0x48, 0x89, 0xfa];
const MOV_R8_RBX: [u8; 3] = [0x49, 0x89, 0xd8];
const CMP_EAX_PISTON: [u8; 3] = [0x83, 0xf8, PISTON as u8];
const MOV_RDX_RBX: [u8; 3] = [0x48, 0x89, 0xda];
const XOR_R8D_R8D: [u8; 3] = [0x45, 0x31, 0xc0];
/// The home space every callee gets (0x20), then rcx, rdx and r8. With the return address on top of the stack this
/// brings rsp to a multiple of 16 for the call.
const MOTOR_FRAME: u8 = 0x38;

/// The wake kinds the stub passes to the decision as its first argument.
pub const BEARING_A: u32 = 0;
pub const BEARING_B: u32 = 1;
pub const PISTON: u32 = 2;

/// Where the stub's motor path goes, and the return addresses that identify the wakes.
#[derive(Clone, Copy, Debug)]
pub struct Targets {
    /// `unsafe extern "C" fn(kind, joint, hinge) -> bool`, returning true to drop the wake. It preserves every volatile
    /// register except rax and its argument registers.
    pub decide: usize,
    pub bearing_a_return: usize,
    pub bearing_b_return: usize,
    pub piston_return: usize,
}

pub struct Thunk {
    pub code: Vec<u8>,
    /// The code's three stack layouts, for its unwind data.
    pub frames: [Frame; 3],
    /// The offset in `code` where activate's own bytes start; they run to the end. A fault there is the game's, from
    /// whichever caller passed the body.
    pub copy: usize,
}

/// Assembles the stub that runs `activate` (activate's bytes) for every call except the wakes named in `targets`.
pub fn assemble(activate: &[u8], targets: Targets) -> Thunk {
    let mut code = Code::default();
    let mut returns_to = |address: usize, kind: u32, branch: [u8; 2]| {
        code.load_rax(address);
        code.bytes(&CMP_AT_RSP_RAX);
        code.bytes(&[MOV_EAX_IMM32]);
        code.bytes(&kind.to_le_bytes());
        code.branch(branch)
    };
    let bearing_a = returns_to(targets.bearing_a_return, BEARING_A, JE_REL32);
    let bearing_b = returns_to(targets.bearing_b_return, BEARING_B, JE_REL32);
    let other = returns_to(targets.piston_return, PISTON, JNE_REL32);

    let motor = code.here();
    code.land(bearing_a);
    code.land(bearing_b);
    code.lower_stack(MOTOR_FRAME);
    let allocated_at = (code.here() - motor) as u8;
    for save in [SAVE_RCX, SAVE_RDX, SAVE_R8] {
        code.bytes(&save);
    }
    code.bytes(&MOV_ECX_EAX);
    code.bytes(&MOV_RDX_RDI);
    code.bytes(&MOV_R8_RBX);
    code.bytes(&CMP_EAX_PISTON);
    let bearing = code.branch(JNE_REL32);
    code.bytes(&MOV_RDX_RBX);
    code.bytes(&XOR_R8D_R8D);
    code.land(bearing);
    code.call(targets.decide);
    for load in [LOAD_RCX, LOAD_RDX, LOAD_R8] {
        code.bytes(&load);
    }
    code.raise_stack(MOTOR_FRAME);

    let decided = code.here();
    code.bytes(&TEST_AL_AL);
    let kept = code.branch(JE_REL32);
    code.bytes(&[RET]);

    let copy = code.here();
    code.land(other);
    code.land(kept);
    code.bytes(activate);

    let frames = [
        Frame {
            range: 0..motor,
            allocation: None,
        },
        Frame {
            range: motor..decided,
            allocation: Some(Allocation {
                ends_at: allocated_at,
                bytes: MOTOR_FRAME,
            }),
        },
        Frame {
            range: decided..code.here(),
            allocation: None,
        },
    ];
    Thunk {
        code: code.finish(),
        frames,
        copy,
    }
}

#[cfg(test)]
mod tests;
