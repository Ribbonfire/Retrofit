//! The machine code createMLCPFast's formation site jumps to. It asks the decision whether to skip the formation of
//! A, then continues with the game's own code down the chosen path:
//!
//! - formed: the site's own bytes, then the rest of the formation at `resume`;
//! - skipped: the two instructions the game runs on its way out of the formation loop (m_A's row count into r14d,
//!   its storage's address into rsi), then `skip_to`, the diagonal blocks.
//!
//! It runs on the game's frame, with rsp as the game has it at the site (16-aligned, fixed for the whole function
//! body). No volatile register is live at the site or at either target, so the thunk may clobber them all: on every
//! path from the site the game writes each one before reading it (checked in the disassembly). Following a call is
//! not enough on its own to assume that, since the game's link-time code generation keeps values in volatile
//! registers across callees that leave them alone. The decision gets the solver object (rdi, which the game keeps for
//! the whole function), infoGlobal and numContactRows; the last two are loaded from the game's frame by the game's own
//! load instructions, replayed at the site's rsp.
//!
//! ```text
//! frame 1     mov rdx, [rsp + ...]       ; the game's load of infoGlobal
//!             mov r11d, [rsp + ...]      ; the game's load of numContactRows
//!             mov r8d, r11d
//!             sub rsp, 0x20              ; the callee's home space; rsp stays 16-aligned for the call
//!             mov rcx, rdi
//!             mov rax, decide
//!             call rax
//!             add rsp, 0x20
//! frame 2     test al, al
//!             jnz skip
//!             <the site's bytes>
//!             mov rax, resume
//!             jmp rax
//! skip:       <the two instructions before skip_to>
//!             mov rax, skip_to
//!             jmp rax
//! ```

use crate::game::build::FullModeSites;
use crate::patch::assembler::{Code, HOME_SPACE, JNE_REL32, TEST_AL_AL};
use crate::patch::stub::{Allocation, Frame};

const MOV_R8D_R11D: [u8; 3] = [0x45, 0x89, 0xd8];
const MOV_RCX_RDI: [u8; 3] = [0x48, 0x89, 0xf9];

/// Where the thunk's calls and jumps go.
#[derive(Clone, Copy, Debug)]
pub struct Targets {
    /// `unsafe extern "C" fn(solver, info, contact_rows) -> bool`, returning true to skip.
    pub decide: usize,
    pub resume: usize,
    pub skip_to: usize,
}

pub struct Thunk {
    pub code: Vec<u8>,
    /// The code's two stack layouts, for its unwind data.
    pub frames: [Frame; 2],
}

/// The thunk for the formation site of `sites`.
pub fn assemble(sites: &FullModeSites, targets: Targets) -> Thunk {
    let mut code = Code::default();
    code.bytes(&sites.formation_info_load.bytes);
    code.bytes(&sites.formation_contact_rows_load.bytes);
    code.bytes(&MOV_R8D_R11D);
    code.lower_stack(HOME_SPACE);
    // 23 bytes in: each load is 8 bytes, the length of its site.
    let allocated_at = code.here() as u8;
    code.bytes(&MOV_RCX_RDI);
    code.call(targets.decide);
    code.raise_stack(HOME_SPACE);

    let branch_at = code.here();
    code.bytes(&TEST_AL_AL);
    let skip = code.branch(JNE_REL32);
    code.bytes(&sites.formation.bytes);
    code.jump(targets.resume);
    code.land(skip);
    for setup in &sites.formation_skip_setup {
        code.bytes(&setup.bytes);
    }
    code.jump(targets.skip_to);

    let frames = [
        Frame {
            range: 0..branch_at,
            allocation: Some(Allocation {
                ends_at: allocated_at,
                bytes: HOME_SPACE,
            }),
        },
        Frame {
            range: branch_at..code.here(),
            allocation: None,
        },
    ];
    Thunk {
        code: code.finish(),
        frames,
    }
}
