use std::arch::global_asm;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::game::build::{BigMapsSites, NewWorldSites, ReachSites, Site};
use crate::game::stored_exe::stored;
use crate::patch::code::PatchError;

// A function framed as WorldData's load is at its checks: the first x at [rbp - 0x45], the other three bounds in
// r13d, r12d and r15d, then the game's four checks as the game has them (each branch a rel32), and resume and refuse
// labels that record which path ran and what the registers held there. It unwinds with this binary's unwind data, as
// the game's load does with the exe's.
global_asm!(
    ".globl retrofit_size_fake",
    ".globl retrofit_size_fake_site",
    ".globl retrofit_size_fake_end",
    ".globl retrofit_size_fake_refuse",
    ".p2align 4",
    "retrofit_size_fake:",
    ".seh_proc retrofit_size_fake",
    "push rbp",
    ".seh_pushreg rbp",
    "push rbx",
    ".seh_pushreg rbx",
    "push r12",
    ".seh_pushreg r12",
    "push r13",
    ".seh_pushreg r13",
    "push r15",
    ".seh_pushreg r15",
    "sub rsp, 0x40",
    ".seh_stackalloc 0x40",
    ".seh_endprologue",
    "mov rbx, rcx",
    "lea rbp, [rsp + 0x60]",
    "mov eax, dword ptr [rbx]",
    "mov dword ptr [rbp - 0x45], eax",
    "mov r13d, dword ptr [rbx + 4]",
    "mov r12d, dword ptr [rbx + 8]",
    "mov r15d, dword ptr [rbx + 12]",
    "mov eax, 0x5a5a5a5a",
    "mov qword ptr [rbx + 0x30], rsp",
    "retrofit_size_fake_site:",
    "mov eax, dword ptr [rbp - 0x45]",
    "cmp eax, -0x20",
    ".byte 0x0f, 0x8c",
    ".long retrofit_size_fake_refuse - . - 4",
    "cmp r13d, -0x20",
    ".byte 0x0f, 0x8c",
    ".long retrofit_size_fake_refuse - . - 4",
    "cmp r12d, 0x20",
    ".byte 0x0f, 0x8f",
    ".long retrofit_size_fake_refuse - . - 4",
    "cmp r15d, 0x20",
    ".byte 0x0f, 0x8f",
    ".long retrofit_size_fake_refuse - . - 4",
    "retrofit_size_fake_end:",
    "mov qword ptr [rbx + 0x10], 1",
    "jmp 2f",
    "retrofit_size_fake_refuse:",
    "mov qword ptr [rbx + 0x10], 2",
    "2:",
    "mov qword ptr [rbx + 0x18], rax",
    "mov dword ptr [rbx + 0x20], r12d",
    "mov dword ptr [rbx + 0x24], r13d",
    "mov dword ptr [rbx + 0x28], r15d",
    "mov qword ptr [rbx + 0x38], rsp",
    "add rsp, 0x40",
    "pop r15",
    "pop r13",
    "pop r12",
    "pop rbx",
    "pop rbp",
    "ret",
    ".seh_endproc",
);

unsafe extern "C" {
    fn retrofit_size_fake(run: *mut Run);
    static retrofit_size_fake_site: u8;
    static retrofit_size_fake_end: u8;
    static retrofit_size_fake_refuse: u8;
}

const OPENED: u64 = 1;
const REFUSED: u64 = 2;

/// The bounds the fake checks, then what it saw at its resume or refuse label.
#[repr(C)]
#[derive(Debug, Default)]
struct Run {
    least_x: i32,
    least_y: i32,
    past_x: i32,
    past_y: i32,
    path: u64,
    rax: u64,
    r12d: i32,
    r13d: i32,
    r15d: i32,
    _padding: i32,
    rsp_at_site: u64,
    rsp_at_label: u64,
}

fn label(label: *const u8) -> usize {
    label as usize
}

fn run([least_x, least_y, past_x, past_y]: [i32; 4]) -> u64 {
    let mut run = Run {
        least_x,
        least_y,
        past_x,
        past_y,
        ..Run::default()
    };
    // SAFETY: the fake reads the bounds and writes what it saw into `run`; its frame is its own.
    unsafe { retrofit_size_fake(&mut run) };
    assert_eq!(run.rax, u64::from(least_x as u32), "eax holds the least x");
    assert_eq!(
        [run.r12d, run.r13d, run.r15d],
        [past_x, least_y, past_y],
        "the bounds' registers as they were"
    );
    assert_eq!(run.rsp_at_label, run.rsp_at_site, "no stack moved");
    run.path
}

// Bounds, then whether the game's checks and the wide checks accept them.
const CASES: [([i32; 4], u64, u64); 11] = [
    ([-32, -32, 32, 32], OPENED, OPENED),
    ([-33, 0, 1, 1], REFUSED, OPENED),
    ([0, -33, 1, 1], REFUSED, OPENED),
    ([-1, -1, 33, 1], REFUSED, OPENED),
    ([-1, -1, 1, 33], REFUSED, OPENED),
    ([-128, -128, 128, 128], REFUSED, OPENED),
    ([-30, -100, 30, 100], REFUSED, OPENED),
    ([-129, 0, 1, 1], REFUSED, REFUSED),
    ([0, -129, 1, 1], REFUSED, REFUSED),
    ([0, 0, 129, 1], REFUSED, REFUSED),
    ([0, 0, 1, 129], REFUSED, REFUSED),
];

// The fake's checks as built, read once before the patching test writes its jump there.
fn fake_site() -> Site {
    static UNPATCHED: OnceLock<Vec<u8>> = OnceLock::new();
    let bytes = UNPATCHED.get_or_init(|| {
        // SAFETY: two labels of the fake, its site and the end of its checks, in this binary's code; the only write
        // there comes after the patching test has called this.
        unsafe {
            let start = &raw const retrofit_size_fake_site;
            let end = &raw const retrofit_size_fake_end;
            std::slice::from_raw_parts(start, end as usize - start as usize).to_vec()
        }
    });
    Site {
        rva: 0x1000,
        bytes: bytes.clone(),
    }
}

fn sites_with(size_checks: Site) -> BigMapsSites {
    let none = || Site {
        rva: 0,
        bytes: Vec::new(),
    };
    BigMapsSites {
        centre_call: none(),
        set_centre: none(),
        editor_read: none(),
        editor_instance_rva: 0,
        surface_finish: none(),
        world_open: none(),
        ground_window: none(),
        assets_window: none(),
        size_checks,
        reach: Ok(ReachSites::none()),
        new_world: Ok(NewWorldSites::none()),
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn the_fake_holds_the_games_checks_on_every_known_build() {
    let fake = fake_site();
    for exe in stored() {
        let game = &exe.big_maps().size_checks;
        // Branch displacements differ between the fake and the game; compare everything else.
        let mut ours = fake.bytes.clone();
        let mut theirs = game.bytes.clone();
        for end in [12, 22, 32, 42] {
            ours[end - 4..end].fill(0);
            theirs[end - 4..end].fill(0);
        }
        assert_eq!(ours, theirs, "{}", exe.version);
    }
}

// A single test, because the patch is permanent and another test would race it.
#[test]
fn the_checks_open_256_cells_a_side_while_wide_and_the_games_32_after() {
    for (bounds, game, _) in CASES {
        assert_eq!(run(bounds), game, "unpatched {bounds:?}");
    }
    let sites = sites_with(fake_site());
    let site = &sites.size_checks;
    let checks = sites.size_checks().expect("the fake has the game's shape");
    let (at, refuse) = (
        label(&raw const retrofit_size_fake_site),
        label(&raw const retrofit_size_fake_refuse),
    );
    assert_eq!(
        at + (checks.refuse_rva - site.rva) as usize,
        refuse,
        "the refusal the checks give is the fake's"
    );
    let wide = Box::leak(Box::new(AtomicBool::new(true)));
    let targets = Targets {
        wide: wide.as_ptr() as usize,
        resume: at + site.bytes.len(),
        refuse,
    };
    // SAFETY: the fake's site holds its checks; nothing runs the fake meanwhile; the targets are its labels.
    let code = unsafe { replace(at, &site.bytes, checks, targets) }.expect("replaced");
    assert!(!code.is_empty());
    for (bounds, _, ours) in CASES {
        assert_eq!(run(bounds), ours, "wide {bounds:?}");
    }
    wide.store(false, Ordering::SeqCst);
    for (bounds, game, _) in CASES {
        assert_eq!(run(bounds), game, "given back {bounds:?}");
    }
    // SAFETY: as above.
    let again = unsafe { replace(at, &site.bytes, checks, targets) }.expect_err("replaced already");
    let jumps = PatchError::AlreadyJumps(code.start);
    assert_eq!(again.to_string(), format!("the size checks' jump: {jumps}"));
}
