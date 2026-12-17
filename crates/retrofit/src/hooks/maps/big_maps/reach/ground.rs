//! The ground window for the editor's own part: its region count, and a list of `LIST_SLOTS` regions instead of the
//! 100 the window keeps on its stack, which 11 x 11 regions overflow. Five near jumps lead from the window into one
//! published block of code (`assemble`); every other part, and the editor's own while another part holds the list,
//! runs as the game has it.
//!
//! The code reads and writes one block of our memory (`block`), which Rust fills with the editor's ground part, its
//! region count and its world's bounds in metres. A region outside the bounds is left out of the list, so the far side
//! of a big window loads nothing past the world's edge.
//!
//! The window's digest pins its code, in which the registers each piece uses are free at its site. The window keeps its
//! part at `[rsp + 0x68]` throughout, and in rdi at the region load. No piece moves the stack.

use std::ops::Range;

use crate::game::build::{
    GAME_LIST_SLOTS, GAME_STORE_FIRST, GAME_STORE_LAST, GAME_STORE_LEN, REGION_METRES, ReachSites,
    STORE_BRANCH,
};
use crate::patch::assembler::{Code, JE_REL32, JNE_REL32};
use crate::patch::code::{self, PatchError, jump_to};
use crate::patch::stub::{self, Frame, JumpedFrom, PublishError};

/// The block's layout.
pub mod block {
    /// u64: the part whose window currently holds the list, or 0.
    pub const OWNER: usize = 0x00;
    /// u64: the editor's ground part, 0 while the editor has no window.
    pub const EDITOR: usize = 0x08;
    /// i32: the editor's regions per side.
    pub const COUNT: usize = 0x10;
    /// Four i32 in metres: the world's first x, one past its last x cell, first y, one past its last y cell.
    pub const BOUNDS: usize = 0x14;
    /// The list: `LIST_SLOTS` u64, each a region's x and y in metres.
    pub const LIST: usize = 0x40;
    pub const LEN: usize = LIST + super::LIST_SLOTS * 8;
}

// The code addresses OWNER with no displacement and every other field with a one-byte displacement.
const _: () = assert!(block::OWNER == 0 && block::LIST < 0x80);

/// List capacity. The 47 x 47 regions that span the largest world from its corner fit with room to spare.
pub const LIST_SLOTS: usize = 4096;

/// The addresses where the game's window continues after each piece.
#[derive(Clone, Copy, Debug)]
struct Resume {
    /// After the region load.
    regions: usize,
    /// The game's refusal of a region past its 100 slots, right after the store site.
    refuse: usize,
    /// The game's store of the region into its own list.
    store: usize,
    /// After the game's store, when the region is done.
    stored: usize,
    /// The sort call.
    sort_call: usize,
    walk: usize,
    release: usize,
}

#[derive(Debug)]
pub enum InstallError {
    /// The branch at the store site does not land on the game's store: the sites are not the window discovery read.
    Store,
    Publish(PublishError),
    /// The site's index in `Sites` order, and the published code, which the earlier sites already jump to.
    Write(usize, PatchError, Range<usize>),
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Store => {
                f.write_str("the ground window's store is not the game's (a Retrofit bug)")
            }
            Self::Publish(error) => write!(f, "the ground list's code: {error}"),
            Self::Write(site, error, _) => write!(f, "the ground window's jump {site}: {error}"),
        }
    }
}

// One piece per site in `Sites`, in the same order.
const PIECES: usize = 5;

/// The game's sites, as addresses, in the order the pieces are assembled.
#[derive(Clone, Copy, Debug)]
pub struct Sites {
    pub regions: usize,
    pub store: usize,
    pub sort: usize,
    pub walk: usize,
    pub release: usize,
}

/// Publishes the code and points the five sites at it. Returns the block and the code; both stay for good, even when
/// a site refuses its jump.
///
/// # Safety
/// `sites` hold the bytes `reach` gives, in the loaded exe's ground window, which stays loaded; no branch lands inside
/// them except at their starts (the window's digest pins its branches); no thread runs them yet
/// (`code::write_near_jump`); `regions_table` is the game's 16-aligned table of four region counts.
pub unsafe fn install(
    sites: Sites,
    reach: &ReachSites,
    regions_table: usize,
) -> Result<(usize, Range<usize>), InstallError> {
    let resume = resume(sites, reach);
    // SAFETY: the store lies inside the window's code, between the store site and the walk (the caller's contract).
    let ends = unsafe {
        let first = (resume.store as *const [u8; 2]).read_unaligned();
        let last = ((resume.stored - 2) as *const [u8; 2]).read_unaligned();
        [first, last]
    };
    if ends != [GAME_STORE_FIRST, GAME_STORE_LAST] {
        return Err(InstallError::Store);
    }
    // The code uses the block's absolute address, so it can live anywhere: zeroed, 8-aligned, never freed.
    let block = Box::leak(vec![0u64; block::LEN / 8].into_boxed_slice()).as_mut_ptr() as usize;
    let (code, starts) = assemble(block, regions_table, reach, resume);
    let frames = [Frame {
        range: 0..code.len(),
        allocation: None,
    }];
    // SAFETY: the caller's contract; the code does not move the stack, so each piece runs on the window's own frame,
    // which one function entry covers at all five sites.
    let start = unsafe { stub::publish(&code, &frames, JumpedFrom::NearBody(sites.regions)) }
        .map_err(InstallError::Publish)?;
    let bytes = [
        &reach.regions_load.bytes,
        &reach.list_store.bytes,
        &reach.list_sort.bytes,
        &reach.list_walk.bytes,
        &reach.list_release.bytes,
    ];
    let addresses = [
        sites.regions,
        sites.store,
        sites.sort,
        sites.walk,
        sites.release,
    ];
    for (index, ((site, expected), piece)) in
        addresses.into_iter().zip(bytes).zip(starts).enumerate()
    {
        // SAFETY: the caller's contract; each piece expects the registers and stack the game has at its site.
        unsafe { code::write_near_jump(site as *mut u8, expected, start + piece) }
            .map_err(|error| InstallError::Write(index, error, start..start + code.len()))?;
    }
    Ok((block, start..start + code.len()))
}

const MOV_RDX_IMM64: [u8; 2] = [0x48, 0xba];
const MOV_RCX_IMM64: [u8; 2] = [0x48, 0xb9];
const MOV_RSI_IMM64: [u8; 2] = [0x48, 0xbe];
const LEA_EDX_RDI_1: [u8; 3] = [0x8d, 0x57, 0x01];
const MOV_RCX_PART: [u8; 5] = [0x48, 0x8b, 0x4c, 0x24, 0x68];
const MOV_RAX_PART: [u8; 5] = [0x48, 0x8b, 0x44, 0x24, 0x68];
const MOV_R15_PART: [u8; 5] = [0x4c, 0x8b, 0x7c, 0x24, 0x68];
const JB_REL32: [u8; 2] = [0x0f, 0x82];
const JAE_REL32: [u8; 2] = [0x0f, 0x83];
const JGE_REL32: [u8; 2] = [0x0f, 0x8d];
const JLE_REL32: [u8; 2] = [0x0f, 0x8e];

// The code and where each piece starts in it: regions, store, sort, walk, release.
fn assemble(
    block: usize,
    regions_table: usize,
    reach: &ReachSites,
    resume: Resume,
) -> (Vec<u8>, [usize; PIECES]) {
    let mut code = Code::default();
    let block_imm = (block as u64).to_le_bytes();
    let mut starts = [0; PIECES];

    // Region load: the editor's count in all four lanes, the game's table for any other part.
    starts[0] = code.here();
    code.bytes(&MOV_RCX_IMM64);
    code.bytes(&block_imm);
    code.bytes(&[0x48, 0x3b, 0x79, block::EDITOR as u8]); // cmp rdi, [rcx + EDITOR]
    let regions_game = code.branch(JNE_REL32);
    code.bytes(&[0x66, 0x0f, 0x6e, 0x41, block::COUNT as u8]); // movd xmm0, [rcx + COUNT]
    code.bytes(&[0x66, 0x0f, 0x70, 0xc0, 0x00]); // pshufd xmm0, xmm0, 0
    code.bytes(&jump_to(resume.regions));
    code.land(regions_game);
    code.bytes(&MOV_RCX_IMM64);
    code.bytes(&(regions_table as u64).to_le_bytes());
    code.bytes(&[0x66, 0x0f, 0x6f, 0x01]); // movdqa xmm0, [rcx]
    code.bytes(&jump_to(resume.regions));

    // Store. A part that holds the list and has already stored into it keeps it, so a run finishes on the list it took
    // even if the editor is forgotten meanwhile (`forget`, from any thread). With nothing stored yet, the hold is left
    // over from a run that never reached the release (an exception), or is this run's own with every region so far
    // outside the world: it is dropped, and only the editor's part may take the list again. Every other part keeps the
    // game's list.
    starts[1] = code.here();
    code.bytes(&MOV_RCX_PART);
    code.bytes(&MOV_RDX_IMM64);
    code.bytes(&block_imm);
    code.bytes(&[0x48, 0x3b, 0x0a]); // cmp rcx, [rdx + OWNER]
    let not_held = code.branch(JNE_REL32);
    code.bytes(&[0x85, 0xff]); // test edi, edi
    let held = code.branch(JNE_REL32);
    code.bytes(&[0x48, 0xc7, 0x02, 0, 0, 0, 0]); // mov qword ptr [rdx + OWNER], 0
    code.land(not_held);
    code.bytes(&[0x48, 0x3b, 0x4a, block::EDITOR as u8]); // cmp rcx, [rdx + EDITOR]
    let not_editor = code.branch(JNE_REL32);
    code.bytes(&[0x85, 0xff]); // test edi, edi
    let not_first = code.branch(JNE_REL32);
    code.bytes(&[0x31, 0xc0]); // xor eax, eax
    code.bytes(&[0xf0, 0x48, 0x0f, 0xb1, 0x0a]); // lock cmpxchg [rdx + OWNER], rcx
    let taken = code.branch(JNE_REL32);
    code.land(held);
    let [x_least, x_past, y_least, y_past] = [0, 4, 8, 12].map(|at| (block::BOUNDS + at) as u8);
    let mut skips = Vec::new();
    for (load, past, least) in [
        ([0x8b, 0x45, 0xb0], x_past, x_least), // mov eax, [rbp - 0x50]: the region's x
        ([0x8b, 0x45, 0xb4], y_past, y_least), // mov eax, [rbp - 0x4c]: its y
    ] {
        code.bytes(&load);
        code.bytes(&[0x3b, 0x42, past]); // cmp eax, [rdx + past]
        skips.push(code.branch(JGE_REL32));
        code.bytes(&[0x05]); // add eax, REGION_METRES
        code.bytes(&REGION_METRES.to_le_bytes());
        code.bytes(&[0x3b, 0x42, least]); // cmp eax, [rdx + least]
        skips.push(code.branch(JLE_REL32));
    }
    code.bytes(&[0x81, 0xff]); // cmp edi, LIST_SLOTS
    code.bytes(&(LIST_SLOTS as u32).to_le_bytes());
    skips.push(code.branch(JAE_REL32));
    code.bytes(&[0x48, 0x8b, 0x45, 0xb0]); // mov rax, [rbp - 0x50]
    code.bytes(&[0x48, 0x89, 0x44, 0xfa, block::LIST as u8]); // mov [rdx + rdi*8 + LIST], rax
    code.bytes(&[0xff, 0xc7]); // inc edi
    for skip in skips {
        code.land(skip);
    }
    code.bytes(&jump_to(resume.stored));
    for game in [not_editor, not_first, taken] {
        code.land(game);
    }
    code.bytes(&LEA_EDX_RDI_1);
    code.bytes(&[0x83, 0xfa, GAME_LIST_SLOTS as u8]); // cmp edx, 100
    let game_store = code.branch(JB_REL32);
    code.bytes(&jump_to(resume.refuse));
    code.land(game_store);
    code.bytes(&jump_to(resume.store));

    // Sort arguments: the list the part filled.
    starts[2] = code.here();
    code.bytes(&MOV_RAX_PART);
    code.bytes(&MOV_RCX_IMM64);
    code.bytes(&block_imm);
    code.bytes(&[0x48, 0x3b, 0x01]); // cmp rax, [rcx + OWNER]
    code.bytes(&[0x48, 0x8d, 0x49, block::LIST as u8]); // lea rcx, [rcx + LIST]
    let sort_ours = code.branch(JE_REL32);
    code.bytes(&[0x48, 0x8d, 0x4d, 0xc0]); // lea rcx, [rbp - 0x40]
    code.land(sort_ours);
    code.bytes(&[0x4a, 0x8d, 0x14, 0xc1]); // lea rdx, [rcx + r8*8]
    code.bytes(&reach.list_sort.bytes[8..12]); // lea r9, [rbp - 0x50], the game's own
    code.bytes(&jump_to(resume.sort_call));

    // Walk start: the same list.
    starts[3] = code.here();
    code.load_rax(block);
    code.bytes(&MOV_R15_PART);
    code.bytes(&[0x4c, 0x3b, 0x38]); // cmp r15, [rax + OWNER]
    code.bytes(&[0x4c, 0x8d, 0x78, block::LIST as u8]); // lea r15, [rax + LIST]
    let walk_ours = code.branch(JE_REL32);
    code.bytes(&reach.list_walk.bytes[..4]); // lea r15, [rbp - 0x40], the game's own
    code.land(walk_ours);
    code.bytes(&reach.list_walk.bytes[4..]); // mov r13, [rbp - 0x70], the game's own
    code.bytes(&jump_to(resume.walk));

    // After the walk: release the list.
    starts[4] = code.here();
    code.bytes(&MOV_RSI_IMM64);
    code.bytes(&block_imm);
    code.bytes(&MOV_RAX_PART);
    code.bytes(&[0x48, 0x3b, 0x06]); // cmp rax, [rsi + OWNER]
    let keep = code.branch(JNE_REL32);
    code.bytes(&[0x48, 0xc7, 0x06, 0, 0, 0, 0]); // mov qword [rsi + OWNER], 0
    code.land(keep);
    code.bytes(&reach.list_release.bytes); // lea rsi, [rdi + 0xc4088], the game's own
    code.bytes(&jump_to(resume.release));

    (code.finish(), starts)
}

// Where each piece returns to the game, from the sites' addresses and lengths.
fn resume(sites: Sites, reach: &ReachSites) -> Resume {
    let after = |site: usize, bytes: &[u8]| site + bytes.len();
    let refuse = after(sites.store, &reach.list_store.bytes);
    let store = refuse + STORE_BRANCH;
    Resume {
        regions: after(sites.regions, &reach.regions_load.bytes),
        refuse,
        store,
        stored: store + GAME_STORE_LEN,
        sort_call: after(sites.sort, &reach.list_sort.bytes),
        walk: after(sites.walk, &reach.list_walk.bytes),
        release: after(sites.release, &reach.list_release.bytes),
    }
}

#[cfg(test)]
mod tests;
