use std::arch::global_asm;
use std::sync::OnceLock;

use super::*;
use crate::game::build::Site;

// A function framed as the ground window is at its five sites: the part at [rsp + 0x68], and in rdi at the region
// load; then a loop that stores each region of the run's list as the game's does (store site, a 0x29-byte refusal,
// the store), the sort arguments, the walk start and the release, every site holding the game's own bytes. Where the
// game calls the sort and walks the list, the fake records the registers and copies the list it was given. It unwinds
// with this binary's unwind data, as the window does with the exe's.
global_asm!(
    ".data",
    ".p2align 4",
    "retrofit_ground_fake_table:",
    ".long 3, 5, 7, 9",
    ".text",
    ".globl retrofit_ground_fake",
    ".globl retrofit_ground_fake_regions",
    ".globl retrofit_ground_fake_store",
    ".globl retrofit_ground_fake_sort",
    ".globl retrofit_ground_fake_walk",
    ".globl retrofit_ground_fake_release",
    ".globl retrofit_ground_fake_table",
    ".p2align 4",
    "retrofit_ground_fake:",
    ".seh_proc retrofit_ground_fake",
    "push rbp",
    ".seh_pushreg rbp",
    "push rbx",
    ".seh_pushreg rbx",
    "push rsi",
    ".seh_pushreg rsi",
    "push rdi",
    ".seh_pushreg rdi",
    "push r12",
    ".seh_pushreg r12",
    "push r13",
    ".seh_pushreg r13",
    "push r14",
    ".seh_pushreg r14",
    "push r15",
    ".seh_pushreg r15",
    "sub rsp, 0x400",
    ".seh_stackalloc 0x400",
    ".seh_endprologue",
    "mov rbx, rcx",
    "lea rbp, [rsp + 0x100]",
    "mov qword ptr [rbx + 0x78], rsp",
    "mov qword ptr [rbx + 0x70], rbp",
    "mov rax, qword ptr [rbx]",
    "mov qword ptr [rsp + 0x68], rax",
    "mov rdi, rax",
    "mov rax, qword ptr [rbx + 0x08]",
    "mov qword ptr [rbp - 0x70], rax",
    "retrofit_ground_fake_regions:",
    ".byte 0x66, 0x0f, 0x6f, 0x05",
    ".long retrofit_ground_fake_table - . - 4",
    "movdqu xmmword ptr [rbx + 0x28], xmm0",
    "xor edi, edi",
    "mov r12, qword ptr [rbx + 0x10]",
    "mov r14d, dword ptr [rbx + 0x18]",
    "retrofit_ground_fake_next:",
    "test r14d, r14d",
    "jz retrofit_ground_fake_listed",
    "mov rax, qword ptr [r12]",
    "mov qword ptr [rbp - 0x50], rax",
    "add r12, 8",
    "dec r14d",
    "retrofit_ground_fake_store:",
    "lea edx, [rdi + 1]",
    "cmp edx, 100",
    "jb retrofit_ground_fake_game_store",
    // The refusal, 0x29 bytes: inc dword ptr [rbx + 0x38], then jump past the store.
    ".byte 0xff, 0x43, 0x38",
    ".byte 0xe9",
    ".long retrofit_ground_fake_stored - . - 4",
    ".fill 0x21, 1, 0x90",
    "retrofit_ground_fake_game_store:",
    ".byte 0x8b, 0xcf",
    "mov rax, qword ptr [rbp - 0x50]",
    "mov qword ptr [rbp + rcx*8 - 0x40], rax",
    ".byte 0x8b, 0xfa",
    "retrofit_ground_fake_stored:",
    "jmp retrofit_ground_fake_next",
    "retrofit_ground_fake_listed:",
    "mov dword ptr [rbx + 0x3c], edi",
    "mov esi, edi",
    "mov r8d, esi",
    "retrofit_ground_fake_sort:",
    "lea rdx, [rbp - 0x40]",
    "lea rdx, [rdx + r8*8]",
    "lea r9, [rbp - 0x50]",
    "lea rcx, [rbp - 0x40]",
    "mov qword ptr [rbx + 0x40], rcx",
    "mov qword ptr [rbx + 0x48], rdx",
    "mov qword ptr [rbx + 0x50], r9",
    "retrofit_ground_fake_walk:",
    "lea r15, [rbp - 0x40]",
    "mov r13, qword ptr [rbp - 0x70]",
    "mov qword ptr [rbx + 0x58], r15",
    "mov qword ptr [rbx + 0x60], r13",
    "mov ecx, esi",
    "mov rsi, r15",
    "mov rdi, qword ptr [rbx + 0x20]",
    "rep movsq",
    "mov rdi, qword ptr [rsp + 0x68]",
    "retrofit_ground_fake_release:",
    "lea rsi, [rdi + 0xc4088]",
    "mov qword ptr [rbx + 0x68], rsi",
    "mov qword ptr [rbx + 0x80], rsp",
    "add rsp, 0x400",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop rdi",
    "pop rsi",
    "pop rbx",
    "pop rbp",
    "ret",
    ".seh_endproc",
);

unsafe extern "C" {
    fn retrofit_ground_fake(run: *mut Run);
    static retrofit_ground_fake_regions: u8;
    static retrofit_ground_fake_store: u8;
    static retrofit_ground_fake_sort: u8;
    static retrofit_ground_fake_walk: u8;
    static retrofit_ground_fake_release: u8;
    static retrofit_ground_fake_table: u8;
}

/// What the fake is given, then what it saw (at the offsets its code writes).
#[repr(C)]
#[derive(Debug, Default)]
struct Run {
    part: u64,
    r13_source: u64,
    regions: u64,
    regions_len: u32,
    _padding: u32,
    walked: u64,
    counts: [i32; 4],
    refused: u32,
    stored: u32,
    sort_rcx: u64,
    sort_rdx: u64,
    sort_r9: u64,
    walk_r15: u64,
    walk_r13: u64,
    release_rsi: u64,
    rbp: u64,
    rsp_at_start: u64,
    rsp_at_end: u64,
}

/// What a run of the window did with its regions.
#[derive(Debug, PartialEq, Eq)]
struct Seen {
    counts: [i32; 4],
    stored: u32,
    refused: u32,
    walked: Vec<(i32, i32)>,
    /// Where the list it sorted and walked lives: the window's stack, or another address.
    list: List,
}

#[derive(Debug, PartialEq, Eq)]
enum List {
    Stack,
    At(usize),
}

const R13_SOURCE: u64 = 0x1234_5678_9abc;

fn run(part: u64, regions: &[(i32, i32)]) -> Seen {
    let packed: Vec<u64> = regions
        .iter()
        .map(|&(x, y)| u64::from(x as u32) | u64::from(y as u32) << 32)
        .collect();
    let mut walked = vec![0u64; regions.len()];
    let mut run = Run {
        part,
        r13_source: R13_SOURCE,
        regions: packed.as_ptr() as u64,
        regions_len: regions.len() as u32,
        walked: walked.as_mut_ptr() as u64,
        ..Run::default()
    };
    // SAFETY: the fake reads the run's regions, writes at most as many into `walked`, and its frame is its own.
    unsafe { retrofit_ground_fake(&mut run) };
    let count = u64::from(run.stored);
    assert_eq!(run.sort_rdx, run.sort_rcx + 8 * count, "the sort's end");
    assert_eq!(
        run.sort_r9,
        run.rbp - 0x50,
        "the sort's key, the game's own"
    );
    assert_eq!(
        run.walk_r15, run.sort_rcx,
        "the walk starts where the sort did"
    );
    assert_eq!(
        run.walk_r13, R13_SOURCE,
        "the walk's second register as the game loads it"
    );
    assert_eq!(
        run.release_rsi,
        part + 0xc_4088,
        "the release as the game has it"
    );
    assert_eq!(run.rsp_at_end, run.rsp_at_start, "no stack moved");
    let list = if run.sort_rcx == run.rbp - 0x40 {
        List::Stack
    } else {
        List::At(run.sort_rcx as usize)
    };
    walked.truncate(run.stored as usize);
    Seen {
        counts: run.counts,
        stored: run.stored,
        refused: run.refused,
        walked: walked
            .iter()
            .map(|&region| (region as u32 as i32, (region >> 32) as u32 as i32))
            .collect(),
        list,
    }
}

fn label(label: *const u8) -> usize {
    label as usize
}

fn sites() -> Sites {
    Sites {
        regions: label(&raw const retrofit_ground_fake_regions),
        store: label(&raw const retrofit_ground_fake_store),
        sort: label(&raw const retrofit_ground_fake_sort),
        walk: label(&raw const retrofit_ground_fake_walk),
        release: label(&raw const retrofit_ground_fake_release),
    }
}

// The fake's sites as built, read once before the patching test writes its jumps there.
fn unpatched() -> &'static ReachSites {
    static UNPATCHED: OnceLock<ReachSites> = OnceLock::new();
    UNPATCHED.get_or_init(|| {
        let sites = sites();
        let site = |at: usize, len: usize| Site {
            rva: 0,
            // SAFETY: the fake's code at one of its labels, written only after this has read it.
            bytes: unsafe { std::slice::from_raw_parts(at as *const u8, len) }.to_vec(),
        };
        let none = || Site {
            rva: 0,
            bytes: Vec::new(),
        };
        ReachSites {
            regions_load: site(sites.regions, 8),
            list_store: site(sites.store, 8),
            list_sort: site(sites.sort, 16),
            list_walk: site(sites.walk, 8),
            list_release: site(sites.release, 7),
            radii_read: none(),
            cells_read: none(),
            windows_call: none(),
            centre_now_call: none(),
        }
    })
}

// The regions of a square, row by row, from `from` to `to` metres in 736 m steps.
fn square(from: i32, to: i32) -> Vec<(i32, i32)> {
    let steps = || (from..=to).step_by(REGION_METRES as usize);
    steps().flat_map(|x| steps().map(move |y| (x, y))).collect()
}

// `count` regions in a row along x from 0.
fn row(count: i32) -> Vec<(i32, i32)> {
    (0..count).map(|index| (index * REGION_METRES, 0)).collect()
}

const GAME_COUNTS: [i32; 4] = [3, 5, 7, 9];

// The game's window: its table's counts, its list on the stack, and a region refused when one more would fill its
// 100 slots (`lea edx, [rdi + 1]; cmp edx, 100; jb`), so 99 at most.
fn assert_as_the_game(part: u64, when: &str) {
    let regions = square(-736, 1472);
    assert_eq!(
        run(part, &regions),
        Seen {
            counts: GAME_COUNTS,
            stored: 16,
            refused: 0,
            walked: regions,
            list: List::Stack,
        },
        "{when}: a square"
    );
    let crowd = row(120);
    assert_eq!(
        run(part, &crowd),
        Seen {
            counts: GAME_COUNTS,
            stored: 99,
            refused: 21,
            walked: crowd[..99].to_vec(),
            list: List::Stack,
        },
        "{when}: past the list's slots"
    );
}

// # Safety
// `block` is the ground code's, and the fake does not run.
unsafe fn set(block: usize, editor: u64, count: i32, bounds: [i32; 4]) {
    // SAFETY: the caller's contract; the fields lie inside the block, aligned.
    unsafe {
        ((block + block::COUNT) as *mut i32).write(count);
        ((block + block::BOUNDS) as *mut [i32; 4]).write(bounds);
        ((block + block::EDITOR) as *mut u64).write(editor);
    }
}

// # Safety
// As for `set`.
unsafe fn hold(block: usize, owner: u64) {
    // SAFETY: the caller's contract.
    unsafe { ((block + block::OWNER) as *mut u64).write(owner) };
}

fn held(block: usize) -> u64 {
    // SAFETY: the block install returned, read while the fake does not run.
    unsafe { ((block + block::OWNER) as *const u64).read() }
}

// A single test, because the patch is permanent and another test would race it.
#[test]
fn the_editors_part_lists_its_own_regions_inside_the_world_and_every_other_part_keeps_the_games() {
    const EDITOR: u64 = 0x7000_0000;
    const OTHER: u64 = 0x7100_0000;
    let reach = unpatched();
    let table = label(&raw const retrofit_ground_fake_table);
    assert_as_the_game(EDITOR, "unpatched");

    let elsewhere = Sites {
        store: sites().walk,
        ..sites()
    };
    // SAFETY: the check reads the fake's code and refuses before anything is published or written.
    let refused = unsafe { install(elsewhere, reach, table) };
    assert!(matches!(refused, Err(InstallError::Store)), "{refused:?}");

    // SAFETY: the fake's sites hold the game's bytes; nothing runs the fake meanwhile; the table is its own.
    let (block, code) = unsafe { install(sites(), reach, table) }.expect("installed");
    assert!(!code.is_empty());
    assert_as_the_game(EDITOR, "no editor named");

    // SAFETY: the block install returned; the fake does not run.
    unsafe { set(block, EDITOR, 13, [0, 1472, -736, 736]) };
    let editors = Seen {
        counts: [13; 4],
        stored: 4,
        refused: 0,
        walked: vec![(0, -736), (0, 0), (736, -736), (736, 0)],
        list: List::At(block + block::LIST),
    };
    assert_eq!(
        run(EDITOR, &square(-736, 1472)),
        editors,
        "the editor's count, and only the regions inside the world: one starting at its far edge or ending at its \
         near one is out"
    );
    // SAFETY: as above.
    let owner = unsafe { ((block + block::OWNER) as *const u64).read() };
    assert_eq!(owner, 0, "the list is free again after the walk");
    assert_as_the_game(OTHER, "another part while the editor is named");
    assert_eq!(
        run(EDITOR, &square(-736, 1472)),
        editors,
        "the editor's again"
    );

    // SAFETY: as above.
    unsafe { set(block, EDITOR, 47, [0, 4_000_000, -1, 1]) };
    let many = row(LIST_SLOTS as i32 + 4);
    assert_eq!(
        run(EDITOR, &many),
        Seen {
            counts: [47; 4],
            stored: LIST_SLOTS as u32,
            refused: 0,
            walked: many[..LIST_SLOTS].to_vec(),
            list: List::At(block + block::LIST),
        },
        "past the game's 100, up to the list's own slots"
    );

    // SAFETY: as above.
    unsafe { set(block, EDITOR, 13, [0, 1472, -736, 736]) };
    // SAFETY: as above.
    unsafe { hold(block, OTHER) };
    let regions = square(-736, 1472);
    assert_eq!(
        run(EDITOR, &regions),
        Seen {
            counts: [13; 4],
            stored: 16,
            refused: 0,
            walked: regions.clone(),
            list: List::Stack,
        },
        "another part holds the list: the editor's count, the game's list"
    );
    assert_eq!(held(block), OTHER, "the hold is the holder's to give up");
    assert_as_the_game(
        OTHER,
        "a hold no run reached the release with, then another part at that address",
    );
    assert_eq!(held(block), 0, "given up at its first region");
    // SAFETY: as above.
    unsafe { hold(block, EDITOR) };
    assert_eq!(
        run(EDITOR, &regions),
        editors,
        "the editor's own leftover hold: given up and taken again"
    );
    assert_eq!(held(block), 0);

    // SAFETY: as above.
    unsafe { set(block, 0, 13, [0, 1472, -736, 736]) };
    assert_as_the_game(EDITOR, "the editor forgotten");

    // SAFETY: as for the install above; the sites now hold the first install's jumps.
    let again = unsafe { install(sites(), reach, table) };
    assert!(
        matches!(
            again,
            Err(InstallError::Write(0, PatchError::AlreadyJumps(_), _))
        ),
        "{again:?}"
    );
}
