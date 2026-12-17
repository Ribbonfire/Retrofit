use std::arch::global_asm;
use std::sync::OnceLock;

use super::*;
use crate::game::stored_exe::stored;

// Two fake functions framed like the drop sites. Each holds its site's instructions as the game has them (except the
// branch past the drop, whose distance is the fake's own), then the game's test of the level, its drop and a skip
// label, and records which path ran and what the registers and frame held there. They run on this binary's unwind
// data, as the game's sites run on the exe's.
global_asm!(
    ".globl retrofit_level_fake_world",
    ".globl retrofit_level_fake_world_site",
    ".globl retrofit_level_fake_world_end",
    ".globl retrofit_level_fake_world_drop",
    ".globl retrofit_level_fake_world_skip",
    ".p2align 4",
    "retrofit_level_fake_world:",
    ".seh_proc retrofit_level_fake_world",
    "push rbx",
    ".seh_pushreg rbx",
    "push rsi",
    ".seh_pushreg rsi",
    "push r12",
    ".seh_pushreg r12",
    "sub rsp, 0x20",
    ".seh_stackalloc 0x20",
    ".seh_endprologue",
    "mov r12, rcx",
    "mov rsi, rdx",
    "mov rbx, r8",
    "mov qword ptr [r12 + 32], rsp",
    "retrofit_level_fake_world_site:",
    "mov eax, dword ptr [rsi + 0x330]",
    "retrofit_level_fake_world_end:",
    "retrofit_level_fake_world_drop:",
    "cmp eax, 8",
    "je 3f",
    "cmp eax, 0xb",
    "jne retrofit_level_fake_world_skip",
    "mov dword ptr [rsi + 0x330], 10",
    "jmp 4f",
    "3:",
    "mov dword ptr [rsi + 0x330], 9",
    "4:",
    "mov qword ptr [r12], 1",
    "jmp 2f",
    "retrofit_level_fake_world_skip:",
    "mov qword ptr [r12], 2",
    "2:",
    "mov qword ptr [r12 + 8], rsi",
    "mov qword ptr [r12 + 16], rbx",
    "mov qword ptr [r12 + 40], rsp",
    "add rsp, 0x20",
    "pop r12",
    "pop rsi",
    "pop rbx",
    "ret",
    ".seh_endproc",
);

global_asm!(
    ".globl retrofit_level_fake_setting",
    ".globl retrofit_level_fake_setting_site",
    ".globl retrofit_level_fake_setting_end",
    ".globl retrofit_level_fake_setting_drop",
    ".globl retrofit_level_fake_setting_skip",
    ".p2align 4",
    "retrofit_level_fake_setting:",
    ".seh_proc retrofit_level_fake_setting",
    "push r12",
    ".seh_pushreg r12",
    "push rsi",
    ".seh_pushreg rsi",
    "sub rsp, 0x68",
    ".seh_stackalloc 0x68",
    ".seh_endprologue",
    "mov r12, rcx",
    "mov esi, edx",
    "mov dword ptr [rsp + 0x50], 0x77",
    "mov qword ptr [r12 + 32], rsp",
    "retrofit_level_fake_setting_site:",
    "cmp esi, 0xb",
    // ja rel32 as in the game; an assembler would pick rel8 for a target this close.
    ".byte 0x0f, 0x87",
    ".long retrofit_level_fake_setting_skip - . - 4",
    "retrofit_level_fake_setting_end:",
    "mov eax, esi",
    "cmp esi, 8",
    "je retrofit_level_fake_setting_drop",
    "cmp eax, 0xb",
    "jne retrofit_level_fake_setting_skip",
    "retrofit_level_fake_setting_drop:",
    "mov dword ptr [rsp + 0x50], 0x27d",
    "mov qword ptr [r12], 1",
    "jmp 2f",
    "retrofit_level_fake_setting_skip:",
    "mov qword ptr [r12], 2",
    "2:",
    "mov eax, dword ptr [rsp + 0x50]",
    "mov qword ptr [r12 + 8], rax",
    "mov qword ptr [r12 + 16], rsi",
    "mov qword ptr [r12 + 40], rsp",
    "add rsp, 0x68",
    "pop rsi",
    "pop r12",
    "ret",
    ".seh_endproc",
);

unsafe extern "C" {
    fn retrofit_level_fake_world(seen: *mut Seen, world: *mut FakeWorld, ring: *const [u64; 3]);
    fn retrofit_level_fake_setting(seen: *mut Seen, level: u32);
    static retrofit_level_fake_world_site: u8;
    static retrofit_level_fake_world_end: u8;
    static retrofit_level_fake_world_drop: u8;
    static retrofit_level_fake_world_skip: u8;
    static retrofit_level_fake_setting_site: u8;
    static retrofit_level_fake_setting_end: u8;
    static retrofit_level_fake_setting_drop: u8;
    static retrofit_level_fake_setting_skip: u8;
}

const DROPPED: u64 = 1;
const SKIPPED: u64 = 2;
const ADVANCED: u32 = 8;
const SMART: u32 = 9;
const SMART_FAST: u32 = 10;
const ADVANCED_FAST: u32 = 11;
const LEVEL_AT: usize = 0x330;
// What the setting's frame slot holds before the drop's write of 0x27d.
const SLOT_BEFORE: u64 = 0x77;
const SLOT_DROPPED: u64 = 0x27d;

/// What the fake recorded after its drop or at its skip label: the path, a register or frame slot each fake keeps for
/// the test, and rsp at the site and at the label.
#[repr(C)]
#[derive(Debug, Default)]
struct Seen {
    path: u64,
    kept: u64,
    other: u64,
    _unused: u64,
    rsp_at_site: u64,
    rsp_at_target: u64,
}

#[repr(C, align(16))]
struct FakeWorld([u8; 0x340]);

impl FakeWorld {
    fn at(level: u32) -> Box<Self> {
        let mut world = Box::new(Self([0; 0x340]));
        world.set_level(level);
        world
    }

    fn level(&self) -> u32 {
        u32::from_le_bytes(self.0[LEVEL_AT..LEVEL_AT + 4].try_into().expect("4 bytes"))
    }

    fn set_level(&mut self, level: u32) {
        self.0[LEVEL_AT..LEVEL_AT + 4].copy_from_slice(&level.to_le_bytes());
    }
}

fn label(label: *const u8) -> usize {
    label as usize
}

// The bytes between two of the fakes' labels.
//
// # Safety
// Both labels lie in one fake's code in this binary's .text, `end` after `start`.
unsafe fn bytes_between(start: *const u8, end: *const u8) -> Vec<u8> {
    // SAFETY: the caller's contract.
    unsafe { std::slice::from_raw_parts(start, label(end) - label(start)) }.to_vec()
}

// The fakes' sites as LevelHoldSites, cut like the game's; the drops and skips are never read from here. Read once,
// before any stub is written: a stub stays in the fake's code, so a test running in parallel that read the sites later
// would see the jump.
fn fake_sites() -> &'static LevelHoldSites {
    static SITES: OnceLock<LevelHoldSites> = OnceLock::new();
    SITES.get_or_init(|| {
        let site = |bytes| Site { rva: 0, bytes };
        // SAFETY: each fake's site label and the label right after its site.
        let (world, setting) = unsafe {
            (
                bytes_between(
                    &raw const retrofit_level_fake_world_site,
                    &raw const retrofit_level_fake_world_end,
                ),
                bytes_between(
                    &raw const retrofit_level_fake_setting_site,
                    &raw const retrofit_level_fake_setting_end,
                ),
            )
        };
        LevelHoldSites {
            world_read: site(world),
            world_drop: site(Vec::new()),
            world_skip: site(Vec::new()),
            setting_check: site(setting),
            setting_drop: site(Vec::new()),
            setting_skip: site(Vec::new()),
        }
    })
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn the_fakes_read_and_check_the_level_as_the_game_does_on_every_known_build() {
    let ours = fake_sites();
    for exe in stored() {
        let theirs = exe.level_hold();
        assert_eq!(ours.world_check(), theirs.world_check(), "{}", exe.version);
        assert_eq!(
            ours.setting_check(),
            theirs.setting_check(),
            "{}",
            exe.version
        );
    }
}

// Patches a fake's site with a stub over the test's own byte and counters.
//
// # Safety
// `site` is one of the fakes' sites, `drop` and `skip` its labels; nothing runs the fake meanwhile.
unsafe fn patch(
    site: &Site,
    check: LevelCheck<'_>,
    labels: (usize, usize, usize),
    keep: &AtomicBool,
    counters: &LevelCounters,
    ring: bool,
) -> Range<usize> {
    let (at, drop, skip) = labels;
    let drop_site = DropSite {
        name: "a fake's site",
        site: at,
        expected: &site.bytes,
        check,
        targets: thunk::Targets {
            drop,
            skip,
            keep: keep.as_ptr() as usize,
            hung: if ring {
                counters.world_hung.as_ptr()
            } else {
                counters.setting_hung.as_ptr()
            } as usize,
            held: if ring {
                counters.world_held.as_ptr()
            } else {
                counters.setting_held.as_ptr()
            } as usize,
            ring: ring.then_some(counters.ring.as_ptr() as usize),
        },
    };
    // SAFETY: the caller's contract.
    let stub = unsafe { drop_site.publish() }.expect("published");
    // SAFETY: as above.
    unsafe { drop_site.write(&stub) }.expect("patched");
    // SAFETY: the site's first NEAR_JUMP_LEN bytes, now the jump.
    let written = unsafe { std::slice::from_raw_parts(at as *const u8, code::NEAR_JUMP_LEN) };
    let displacement = i32::from_le_bytes(written[1..].try_into().expect("4 bytes"));
    assert_eq!(written[0], 0xe9, "jmp rel32");
    assert_eq!(
        (at + code::NEAR_JUMP_LEN).checked_add_signed(displacement as isize),
        Some(stub.start)
    );
    // SAFETY: as above.
    let again = unsafe { drop_site.write(&stub) };
    assert!(
        matches!(again, Err(PatchError::AlreadyJumps(to)) if to == stub.start),
        "{again:?}"
    );
    stub
}

fn counts(counters: &LevelCounters) -> [u64; 4] {
    [
        &counters.world_hung,
        &counters.world_held,
        &counters.setting_hung,
        &counters.setting_held,
    ]
    .map(|counter| counter.load(Ordering::Relaxed))
}

fn run_world(world: &mut FakeWorld, ring: &[u64; 3]) -> Seen {
    let mut seen = Seen::default();
    // SAFETY: the fake reads and writes `world`'s level and `seen`, and the stub copies `ring`; its frame is its own.
    unsafe { retrofit_level_fake_world(&mut seen, world, ring) };
    seen
}

fn run_setting(level: u32) -> Seen {
    let mut seen = Seen::default();
    // SAFETY: the fake writes `seen` and its own frame.
    unsafe { retrofit_level_fake_setting(&mut seen, level) };
    seen
}

// One test per fake: a patch is permanent, and a second test on the same fake would race it.
#[test]
fn the_world_stub_drops_either_advanced_level_unless_kept_and_counts_and_copies_each_hung_step() {
    let ring = [
        0x1111_2222_3333_4444,
        0x5555_6666_7777_8888,
        0x0000_0001_0000_0abc,
    ];
    let mut world = FakeWorld::at(ADVANCED_FAST);
    let unpatched = run_world(&mut world, &ring);
    assert_eq!((unpatched.path, world.level()), (DROPPED, SMART_FAST));

    let (keep, counters) = (AtomicBool::new(false), LevelCounters::new());
    let sites = fake_sites();
    let labels = (
        label(&raw const retrofit_level_fake_world_site),
        label(&raw const retrofit_level_fake_world_drop),
        label(&raw const retrofit_level_fake_world_skip),
    );
    // SAFETY: the world fake's site and labels; this test alone runs the fake.
    unsafe {
        patch(
            &sites.world_read,
            sites.world_check().expect("the world fake's shape"),
            labels,
            &keep,
            &counters,
            true,
        )
    };

    for (level, kept, path, level_after, counted) in [
        (ADVANCED, false, DROPPED, SMART, [1, 0, 0, 0]),
        (ADVANCED_FAST, false, DROPPED, SMART_FAST, [2, 0, 0, 0]),
        (ADVANCED, true, SKIPPED, ADVANCED, [3, 1, 0, 0]),
        (ADVANCED_FAST, true, SKIPPED, ADVANCED_FAST, [4, 2, 0, 0]),
        (SMART, true, SKIPPED, SMART, [4, 2, 0, 0]),
        (SMART_FAST, false, SKIPPED, SMART_FAST, [4, 2, 0, 0]),
    ] {
        keep.store(kept, Ordering::Relaxed);
        world.set_level(level);
        let world_at = &raw const *world as u64;
        let seen = run_world(&mut world, &ring);
        let case = format!("level {level}, kept {kept}: {seen:x?}");
        assert_eq!(seen.path, path, "{case}");
        assert_eq!(world.level(), level_after, "{case}");
        assert_eq!(counts(&counters), counted, "{case}");
        assert_eq!(seen.kept, world_at, "rsi kept: {case}");
        assert_eq!(seen.other, ring.as_ptr() as u64, "rbx kept: {case}");
        assert_eq!(seen.rsp_at_target, seen.rsp_at_site, "{case}");
    }
    assert_eq!(
        counters
            .ring
            .each_ref()
            .map(|qword| qword.load(Ordering::Relaxed)),
        ring,
        "the hung step's ring, copied whole"
    );
}

#[test]
fn the_setting_stub_drops_either_advanced_level_unless_kept_and_counts_each_drop() {
    let unpatched = run_setting(ADVANCED_FAST);
    assert_eq!((unpatched.path, unpatched.kept), (DROPPED, SLOT_DROPPED));

    let (keep, counters) = (AtomicBool::new(false), LevelCounters::new());
    let sites = fake_sites();
    let labels = (
        label(&raw const retrofit_level_fake_setting_site),
        label(&raw const retrofit_level_fake_setting_drop),
        label(&raw const retrofit_level_fake_setting_skip),
    );
    // SAFETY: the setting fake's site and labels; this test alone runs the fake.
    unsafe {
        patch(
            &sites.setting_check,
            sites.setting_check().expect("the setting fake's shape"),
            labels,
            &keep,
            &counters,
            false,
        )
    };

    for (level, kept, path, slot, counted) in [
        (ADVANCED, false, DROPPED, SLOT_DROPPED, [0, 0, 1, 0]),
        (ADVANCED_FAST, false, DROPPED, SLOT_DROPPED, [0, 0, 2, 0]),
        (ADVANCED, true, SKIPPED, SLOT_BEFORE, [0, 0, 3, 1]),
        (ADVANCED_FAST, true, SKIPPED, SLOT_BEFORE, [0, 0, 4, 2]),
        (SMART, true, SKIPPED, SLOT_BEFORE, [0, 0, 4, 2]),
        (SMART_FAST, false, SKIPPED, SLOT_BEFORE, [0, 0, 4, 2]),
        (ADVANCED_FAST + 1, false, SKIPPED, SLOT_BEFORE, [0, 0, 4, 2]),
    ] {
        keep.store(kept, Ordering::Relaxed);
        let seen = run_setting(level);
        let case = format!("level {level}, kept {kept}: {seen:x?}");
        assert_eq!(seen.path, path, "{case}");
        assert_eq!(seen.kept, slot, "the frame slot the drop writes: {case}");
        assert_eq!(seen.other, u64::from(level), "esi kept: {case}");
        assert_eq!(seen.rsp_at_target, seen.rsp_at_site, "{case}");
        assert_eq!(counts(&counters), counted, "{case}");
    }
}

#[test]
fn the_level_is_kept_only_once_both_stubs_are_in() {
    assert!(INSTALLED.get().is_none(), "no test installs the real stubs");
    assert!(!set_kept(true));
    assert!(!is_kept());
}
