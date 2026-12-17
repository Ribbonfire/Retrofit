use std::arch::global_asm;
use std::ptr;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize};

use retrofit_mlcp::GAME_CFM;

use super::*;
use crate::game::build::Site;
use crate::game::bullet::mlcp_solver::test_objects::{CONTACT_ROWS, TestSolver, info};
use crate::game::bullet::test_objects::{HOOKED_VTABLE, TEST_DETOUR};
use crate::game::stored_exe::stored;
use crate::hooks::optimization::jform_locate::LocateError;
use crate::patch::stub::test_unwind::unwind_out_of;

// A decider over the test's own counters, table, switch and call target. The target is the test objects' hooked
// vtable.
struct Fixture {
    counters: FullCounters,
    table: Table<2>,
    off: AtomicBool,
    paused: AtomicBool,
    target: CallTarget,
}

impl Fixture {
    fn new() -> Self {
        Self {
            counters: FullCounters::new(),
            table: Table::new(),
            off: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            target: CallTarget {
                vtable: HOOKED_VTABLE.as_ptr() as usize,
                slot: &raw const HOOKED_VTABLE[1] as usize,
                detour: TEST_DETOUR,
            },
        }
    }

    fn decide(
        &self,
        solver: &TestSolver,
        info: *const ContactSolverInfo,
        contact_rows: u32,
    ) -> bool {
        let decider = Decider {
            counters: &self.counters,
            table: &self.table,
            off: &self.off,
            paused: &self.paused,
            target: Some(&self.target),
        };
        // SAFETY: a live test object past its formation, written by no one meanwhile; `info` is null or live.
        unsafe { decider.decide(solver.pointer(), info, contact_rows) }
    }
}

#[test]
fn a_j_form_that_is_located_is_skipped_and_recorded_with_its_settings() {
    let (fixture, solver, info) = (Fixture::new(), TestSolver::new(GAME_CFM), info(false));
    assert!(fixture.decide(&solver, &info, CONTACT_ROWS));
    assert_eq!(
        fixture.table.take(solver.a_pointer() as usize),
        Some(Pending {
            cfm: GAME_CFM,
            contact_rows: CONTACT_ROWS
        })
    );
    fixture.counters.assert_counted(|c| c.skipped.bump());
}

#[test]
fn each_reason_to_form_a_forms_it_and_records_nothing() {
    let solver = TestSolver::new(GAME_CFM);
    let a = solver.a_pointer() as usize;

    let split = Fixture::new();
    assert!(!split.decide(&solver, &info(true), CONTACT_ROWS));
    split
        .counters
        .assert_counted(|c| c.formed_split_impulse.bump());

    let no_info = Fixture::new();
    assert!(!no_info.decide(&solver, ptr::null(), CONTACT_ROWS));
    no_info
        .counters
        .assert_counted(|c| c.formed_no_settings.bump());

    let off = Fixture::new();
    off.off.store(true, Ordering::Relaxed);
    assert!(!off.decide(&solver, &info(false), CONTACT_ROWS));
    off.counters.assert_counted(|c| c.formed_off.bump());

    let paused = Fixture::new();
    paused.paused.store(true, Ordering::Relaxed);
    assert!(!paused.decide(&solver, &info(false), CONTACT_ROWS));
    paused.counters.assert_counted(|c| c.formed_off.bump());
    assert!(!paused.table.contains(solver.a_pointer() as usize));
    paused.paused.store(false, Ordering::Relaxed);
    assert!(
        paused.decide(&solver, &info(false), CONTACT_ROWS),
        "skipping comes back with the speed-ups"
    );

    let unlocated = Fixture::new();
    assert!(!unlocated.decide(&solver, &info(false), 2));
    unlocated.counters.assert_counted(|c| {
        c.located(LocateError::ContactRows(2));
    });

    let full = Fixture::new();
    for other in [0x1000, 0x2000] {
        full.table
            .record(
                other,
                Pending {
                    cfm: 1.0,
                    contact_rows: 1,
                },
            )
            .expect("room");
    }
    assert!(!full.decide(&solver, &info(false), CONTACT_ROWS));
    full.counters.assert_counted(|c| c.formed_table_full.bump());

    for fixture in [split, no_info, off, unlocated, full] {
        assert!(!fixture.table.contains(a));
    }
}

#[test]
fn a_call_that_would_not_reach_the_detour_keeps_the_formation() {
    let solver = TestSolver::new(GAME_CFM);
    let a = solver.a_pointer() as usize;
    let mut other_class = Fixture::new();
    other_class.target.vtable += 8;
    let mut slot_hooked_after_us = Fixture::new();
    slot_hooked_after_us.target.detour += 1;
    for fixture in [&other_class, &slot_hooked_after_us] {
        assert!(!fixture.decide(&solver, &info(false), CONTACT_ROWS));
        fixture
            .counters
            .assert_counted(|c| c.formed_not_ours.bump());
        assert!(!fixture.table.contains(a));
    }

    let mut no_solver = TestSolver::new(GAME_CFM);
    no_solver.object_mut().set_null_solver();
    let fixture = Fixture::new();
    assert!(!fixture.decide(&no_solver, &info(false), CONTACT_ROWS));
    fixture
        .counters
        .assert_counted(|c| c.formed_not_ours.bump());

    let unset = Fixture::new();
    let decider = Decider {
        counters: &unset.counters,
        table: &unset.table,
        off: &unset.off,
        paused: &unset.paused,
        target: None,
    };
    // SAFETY: as in `Fixture::decide`.
    assert!(!unsafe { decider.decide(solver.pointer(), &info(false), CONTACT_ROWS) });
    unset.counters.assert_counted(|c| c.formed_not_ours.bump());
}

#[test]
fn a_record_no_call_took_is_counted_and_never_outlives_the_next_formation() {
    let solver = TestSolver::new(GAME_CFM);
    let a = solver.a_pointer() as usize;
    let stale = Pending {
        cfm: 1.0,
        contact_rows: 3,
    };

    let formed = Fixture::new();
    formed.table.record(a, stale).expect("room");
    assert!(!formed.decide(&solver, &info(true), CONTACT_ROWS));
    assert!(
        !formed.table.contains(a),
        "a formed A must not read as unformed"
    );
    formed.counters.assert_counted(|c| {
        c.stale.bump();
        c.formed_split_impulse.bump();
    });

    let paused = Fixture::new();
    paused.paused.store(true, Ordering::Relaxed);
    paused.table.record(a, stale).expect("room");
    assert!(!paused.decide(&solver, &info(false), CONTACT_ROWS));
    assert!(
        !paused.table.contains(a),
        "a formation while paused clears a stale record too"
    );
    paused.counters.assert_counted(|c| {
        c.stale.bump();
        c.formed_off.bump();
    });

    let skipped = Fixture::new();
    skipped.table.record(a, stale).expect("room");
    assert!(skipped.decide(&solver, &info(false), CONTACT_ROWS));
    assert_eq!(
        skipped.table.take(a).map(|p| p.contact_rows),
        Some(CONTACT_ROWS)
    );
    assert_eq!(skipped.table.take(a), None, "one record per matrix");
    skipped.counters.assert_counted(|c| {
        c.stale.bump();
        c.skipped.bump();
    });
}

// A function framed the way createMLCPFast is at its formation site, called through a framed caller so that unwinding
// from the thunk has a known place to reach. It stores infoGlobal and numContactRows in the frame slots the game loads
// them from, puts markers in the registers the thunk must set or preserve, runs the game's site bytes (checked against
// the stored exe by `the_copied_instructions_are_createmlcpfasts_on_every_known_build`) and lands on the resume or the
// skip-to label, each of which writes what it found into `Seen`.
//
// fn retrofit_formation_fake_caller(seen: *mut Seen, solver: *const FakeSolver, info: usize, contact_rows: u32)
global_asm!(
    ".globl retrofit_formation_fake_caller",
    ".globl retrofit_formation_fake_return",
    ".globl retrofit_formation_fake_site",
    ".globl retrofit_formation_fake_resume",
    ".globl retrofit_formation_fake_skip_to",
    ".p2align 4",
    "retrofit_formation_fake_caller:",
    ".seh_proc retrofit_formation_fake_caller",
    "sub rsp, 0x28",
    ".seh_stackalloc 0x28",
    ".seh_endprologue",
    "call retrofit_formation_fake",
    "retrofit_formation_fake_return:",
    "add rsp, 0x28",
    "ret",
    ".seh_endproc",
    ".p2align 4",
    "retrofit_formation_fake:",
    ".seh_proc retrofit_formation_fake",
    "push rbx",
    ".seh_pushreg rbx",
    "push rsi",
    ".seh_pushreg rsi",
    "push rdi",
    ".seh_pushreg rdi",
    "push r12",
    ".seh_pushreg r12",
    "push r14",
    ".seh_pushreg r14",
    "sub rsp, 0x1d0",
    ".seh_stackalloc 0x1d0",
    ".seh_endprologue",
    "mov r12, rcx",
    "mov rdi, rdx",
    "mov qword ptr [rsp + 0x1c8], r8",
    "mov dword ptr [rsp + 0x1c0], r9d",
    "movabs rbx, 0x0b0b0b0b0b0b0b0b",
    "movabs rsi, 0x5151515151515151",
    "movabs r8, 0x0808080808080808",
    "movabs r14, 0x1414141414141414",
    "mov qword ptr [r12 + 48], rsp",
    "retrofit_formation_fake_site:",
    "lea rsi, [rdi + 0x1a0]",
    "movsxd r8, dword ptr [rdi + 0x194]",
    "retrofit_formation_fake_resume:",
    "mov qword ptr [r12], 1",
    "jmp retrofit_formation_fake_seen",
    "retrofit_formation_fake_skip_to:",
    "mov qword ptr [r12], 2",
    "retrofit_formation_fake_seen:",
    "mov qword ptr [r12 + 8], rsi",
    "mov qword ptr [r12 + 16], r8",
    "mov qword ptr [r12 + 24], r14",
    "mov qword ptr [r12 + 32], rbx",
    "mov qword ptr [r12 + 40], rdi",
    "mov qword ptr [r12 + 56], rsp",
    "add rsp, 0x1d0",
    "pop r14",
    "pop r12",
    "pop rdi",
    "pop rsi",
    "pop rbx",
    "ret",
    ".seh_endproc",
);

// The instructions full mode's sites carry, as createMLCPFast has them; never run. `sites` reads them from here, and an
// ignored test compares them with the stored exes. The fake's site above must hold the same two as the first.
global_asm!(
    ".globl retrofit_formation_test_formation",
    ".globl retrofit_formation_test_info_load",
    ".globl retrofit_formation_test_contact_rows_load",
    ".globl retrofit_formation_test_row_count_load",
    ".globl retrofit_formation_test_storage_address",
    ".globl retrofit_formation_test_copied_end",
    "retrofit_formation_test_formation:",
    "lea rsi, [rdi + 0x1a0]",
    "movsxd r8, dword ptr [rdi + 0x194]",
    "retrofit_formation_test_info_load:",
    "mov rdx, qword ptr [rsp + 0x1c8]",
    "retrofit_formation_test_contact_rows_load:",
    "mov r11d, dword ptr [rsp + 0x1c0]",
    "retrofit_formation_test_row_count_load:",
    "mov r14d, dword ptr [rdi + 0x2f4]",
    "retrofit_formation_test_storage_address:",
    "lea rsi, [rdi + 0x1a0]",
    "retrofit_formation_test_copied_end:",
);

// The decision's entry: keeps rsp as the thunk's call left it, then continues into `test_decide` with the stack as is.
global_asm!(
    ".globl retrofit_formation_test_decide",
    "retrofit_formation_test_decide:",
    "mov qword ptr [rip + {entry}], rsp",
    "jmp {decide}",
    entry = sym ENTRY_RSP,
    decide = sym test_decide,
);

unsafe extern "C" {
    fn retrofit_formation_fake_caller(
        seen: *mut Seen,
        solver: *const FakeSolver,
        info: usize,
        contact_rows: u32,
    );
    fn retrofit_formation_test_decide(
        solver: *const MlcpSolver,
        info: *const ContactSolverInfo,
        contact_rows: u32,
    ) -> bool;
    static retrofit_formation_fake_return: u8;
    static retrofit_formation_fake_site: u8;
    static retrofit_formation_fake_resume: u8;
    static retrofit_formation_fake_skip_to: u8;
    static retrofit_formation_test_formation: u8;
    static retrofit_formation_test_info_load: u8;
    static retrofit_formation_test_contact_rows_load: u8;
    static retrofit_formation_test_row_count_load: u8;
    static retrofit_formation_test_storage_address: u8;
    static retrofit_formation_test_copied_end: u8;
}

#[repr(C)]
#[derive(Debug, Default)]
struct Seen {
    path: u64,
    rsi: u64,
    r8: u64,
    r14: u64,
    rbx: u64,
    rdi: u64,
    rsp_at_site: u64,
    rsp_at_target: u64,
}

const FORMED: u64 = 1;
const SKIPPED: u64 = 2;
const RBX_MARKER: u64 = 0x0b0b_0b0b_0b0b_0b0b;
const R14_MARKER: u64 = 0x1414_1414_1414_1414;
// The fake's frame at its site: 0x1d0 bytes of locals, five saved registers and the return address.
const FAKE_FRAME: u64 = 0x1d0 + 5 * 8 + 8;

// The fields the site and the skip path read: m_A's row count at +0x194 for the formed path's memset (negative here,
// to see it sign-extended) and at +0x2f4 for the skip path (top bit set, to see it zero-extended).
#[repr(C, align(16))]
struct FakeSolver([u8; 0x300]);

impl FakeSolver {
    fn new() -> Box<Self> {
        let mut solver = Box::new(Self([0; 0x300]));
        solver.0[0x194..0x198].copy_from_slice(&(-5i32).to_le_bytes());
        solver.0[0x2f4..0x2f8].copy_from_slice(&0x8000_0007u32.to_le_bytes());
        solver
    }
}

static ENTRY_RSP: AtomicUsize = AtomicUsize::new(0);
static SKIP: AtomicBool = AtomicBool::new(false);
static GOT_SOLVER: AtomicUsize = AtomicUsize::new(0);
static GOT_INFO: AtomicUsize = AtomicUsize::new(0);
static GOT_ROWS: AtomicU32 = AtomicU32::new(0);
static STUB: AtomicUsize = AtomicUsize::new(0);
static UNWOUND_RIP: AtomicU64 = AtomicU64::new(0);
static UNWOUND_RSP: AtomicU64 = AtomicU64::new(0);

// Records what the thunk passed and where unwinding from here leaves the thunk's frame, and answers as SKIP says.
unsafe extern "C" fn test_decide(
    solver: *const MlcpSolver,
    info: *const ContactSolverInfo,
    contact_rows: u32,
) -> bool {
    GOT_SOLVER.store(solver as usize, Ordering::Relaxed);
    GOT_INFO.store(info as usize, Ordering::Relaxed);
    GOT_ROWS.store(contact_rows, Ordering::Relaxed);
    if let Some((rip, rsp)) = unwind_out_of(STUB.load(Ordering::Relaxed)) {
        UNWOUND_RIP.store(rip, Ordering::Relaxed);
        UNWOUND_RSP.store(rsp, Ordering::Relaxed);
    }
    SKIP.load(Ordering::Relaxed)
}

// The sites patch_site and the thunk read, built from the instructions above; the copy, the resume and the skip-to are
// the fake's own labels here and are never read from these.
fn sites() -> &'static FullModeSites {
    static SITES: OnceLock<FullModeSites> = OnceLock::new();
    SITES.get_or_init(|| {
        let labels = [
            &raw const retrofit_formation_test_formation as usize,
            &raw const retrofit_formation_test_info_load as usize,
            &raw const retrofit_formation_test_contact_rows_load as usize,
            &raw const retrofit_formation_test_row_count_load as usize,
            &raw const retrofit_formation_test_storage_address as usize,
            &raw const retrofit_formation_test_copied_end as usize,
        ];
        let site = |index: usize| Site {
            rva: 0,
            // SAFETY: the instructions between two of the labels, in this binary's .text.
            bytes: unsafe {
                std::slice::from_raw_parts(
                    labels[index] as *const u8,
                    labels[index + 1] - labels[index],
                )
            }
            .to_vec(),
        };
        let unread = || Site {
            rva: 0,
            bytes: Vec::new(),
        };
        FullModeSites {
            copy_lower_to_upper: unread(),
            formation: site(0),
            formation_resume: unread(),
            formation_skip_to: unread(),
            formation_info_load: site(1),
            formation_contact_rows_load: site(2),
            formation_skip_setup: [site(3), site(4)],
        }
    })
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn the_copied_instructions_are_createmlcpfasts_on_every_known_build() {
    let ours = sites();
    for exe in stored() {
        let theirs = exe.full_mode();
        for (name, ours, theirs) in [
            ("formation site", &ours.formation, &theirs.formation),
            (
                "infoGlobal load",
                &ours.formation_info_load,
                &theirs.formation_info_load,
            ),
            (
                "contact rows load",
                &ours.formation_contact_rows_load,
                &theirs.formation_contact_rows_load,
            ),
            (
                "row count load",
                &ours.formation_skip_setup[0],
                &theirs.formation_skip_setup[0],
            ),
            (
                "storage address",
                &ours.formation_skip_setup[1],
                &theirs.formation_skip_setup[1],
            ),
        ] {
            assert_eq!(ours.bytes, theirs.bytes, "{} {name}", exe.version);
        }
    }
}

fn run_fake(solver: &FakeSolver, info: usize, contact_rows: u32) -> Seen {
    let mut seen = Seen::default();
    // SAFETY: the fake reads 0x300 bytes of `solver` at most and writes `seen`; its frame is its own.
    unsafe { retrofit_formation_fake_caller(&mut seen, solver, info, contact_rows) };
    seen
}

// A single test, because its patch to the fake is permanent and other tests would race it.
#[test]
fn the_thunk_keeps_the_sites_contract_on_both_paths_and_a_site_is_patched_once() {
    let solver = FakeSolver::new();
    let solver_at = &raw const *solver as u64;
    let (info, rows) = (0x1234_5678_9abc_def0usize, 3);

    let unpatched = run_fake(&solver, info, rows);
    assert_eq!(unpatched.path, FORMED);
    assert_eq!(unpatched.rsi, solver_at + 0x1a0);
    assert_eq!(unpatched.r8, (-5i64) as u64);

    let site = &raw const retrofit_formation_fake_site as usize;
    let targets = thunk::Targets {
        decide: retrofit_formation_test_decide as *const () as usize,
        resume: &raw const retrofit_formation_fake_resume as usize,
        skip_to: &raw const retrofit_formation_fake_skip_to as usize,
    };
    let sites = sites();
    // SAFETY: the fake is framed as createMLCPFast is at its site, holds the game's site bytes there, and runs on this
    // thread only.
    let published = unsafe { patch_site(sites, site, targets) }.expect("patched");
    // SAFETY: the site's 14 bytes, now the jump.
    let jump = unsafe { std::slice::from_raw_parts(site as *const u8, code::JUMP_LEN) };
    let stub = code::jump_target(jump).expect("the site jumps");
    assert_eq!(
        published,
        stub..stub + thunk::assemble(sites, targets).code.len(),
        "the code returned for the fault watch is the code the site jumps to"
    );
    STUB.store(stub, Ordering::Relaxed);

    for (skip, path) in [(false, FORMED), (true, SKIPPED)] {
        SKIP.store(skip, Ordering::Relaxed);
        UNWOUND_RIP.store(0, Ordering::Relaxed);
        UNWOUND_RSP.store(0, Ordering::Relaxed);
        let seen = run_fake(&solver, info, rows);
        assert_eq!(seen.path, path, "{seen:x?}");
        assert_eq!(GOT_SOLVER.load(Ordering::Relaxed), solver_at as usize);
        assert_eq!(GOT_INFO.load(Ordering::Relaxed), info);
        assert_eq!(GOT_ROWS.load(Ordering::Relaxed), rows);
        assert_eq!(
            ENTRY_RSP.load(Ordering::Relaxed) % 16,
            8,
            "the call leaves rsp as the convention has it at a function's entry"
        );
        assert_eq!(
            UNWOUND_RIP.load(Ordering::Relaxed),
            &raw const retrofit_formation_fake_return as u64,
            "unwinding the thunk's frame undoes the game function's prolog and returns to its caller"
        );
        assert_eq!(
            UNWOUND_RSP.load(Ordering::Relaxed),
            seen.rsp_at_site + FAKE_FRAME,
            "with the caller's rsp"
        );
        assert_eq!(seen.rsi, solver_at + 0x1a0, "{seen:x?}");
        assert_eq!(seen.rbx, RBX_MARKER);
        assert_eq!(seen.rdi, solver_at);
        assert_eq!(seen.rsp_at_target, seen.rsp_at_site);
        if skip {
            assert_eq!(seen.r14, 0x8000_0007, "the row count, zero-extended");
        } else {
            assert_eq!(
                seen.r8,
                (-5i64) as u64,
                "the site's own load, sign-extended"
            );
            assert_eq!(seen.r14, R14_MARKER);
        }
    }

    // SAFETY: as above.
    let again = unsafe { patch_site(sites, site, targets) }
        .expect_err("it jumps already")
        .to_string();
    assert!(
        again.ends_with(&format!("already jumps to {:#x}", stub)),
        "{again}"
    );
}

#[test]
fn the_thunk_says_where_its_stack_changes() {
    let thunk = thunk::assemble(
        sites(),
        thunk::Targets {
            decide: 0x1111,
            resume: 0x2222,
            skip_to: 0x3333,
        },
    );
    let [allocated, on_site] = &thunk.frames;
    let allocation = allocated.allocation.expect("the home space");
    let ends_at = usize::from(allocation.ends_at);
    assert_eq!(allocation.bytes, 0x20);
    assert_eq!(
        thunk.code[ends_at - 4..ends_at],
        [0x48, 0x83, 0xec, 0x20],
        "the allocation ends right after sub rsp, 0x20"
    );
    assert_eq!(
        thunk.code[allocated.range.end - 4..allocated.range.end],
        [0x48, 0x83, 0xc4, 0x20],
        "the first frame ends with the stack given back"
    );
    assert_eq!(on_site.range, allocated.range.end..thunk.code.len());
    assert!(on_site.allocation.is_none());
}
