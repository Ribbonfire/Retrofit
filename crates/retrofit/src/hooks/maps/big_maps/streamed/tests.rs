use std::arch::global_asm;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64};

use super::*;
use crate::game::build::{SETTINGS_DONE_LEN, Site};
use crate::game::stored_exe::stored;
use crate::patch::stub::test_unwind::unwound;

const CREATIVE_CUSTOM: u32 = 4;
const CREATIVE_CUSTOM_MULTIPLAYER: u32 = 0x11;
const SURVIVAL: u32 = 1;

fn world(mode: u32, side: [i32; 2]) -> World {
    let [width, height] = side;
    World {
        mode,
        script_gave_static: false,
        is_static: true,
        bounds: [
            -width / 2,
            width - width / 2 - 1,
            -height / 2,
            height - height / 2 - 1,
        ],
    }
}

#[test]
fn a_world_builder_world_past_32_by_32_streams() {
    for side in [
        [33, 32],
        [32, 33],
        [64, 64],
        [60, 200],
        [256, 256],
        [1025, 1],
    ] {
        for mode in [CREATIVE_CUSTOM, CREATIVE_CUSTOM_MULTIPLAYER] {
            assert!(world(mode, side).streams(), "{side:?} in mode {mode}");
        }
    }
}

#[test]
fn up_to_1024_cells_stays_static() {
    for side in [[32, 32], [1, 1], [16, 64], [64, 16], [1024, 1], [31, 33]] {
        let world = world(CREATIVE_CUSTOM, side);
        assert!(world.cells() <= 1024, "{side:?}");
        assert!(!world.streams(), "{side:?}");
    }
}

#[test]
fn other_modes_a_script_s_choice_and_streamed_terrain_are_left_alone() {
    assert!(!world(SURVIVAL, [256, 256]).streams());
    assert!(!world(0, [256, 256]).streams());
    let script = World {
        script_gave_static: true,
        ..world(CREATIVE_CUSTOM, [256, 256])
    };
    assert!(!script.streams());
    let streamed = World {
        is_static: false,
        ..world(CREATIVE_CUSTOM, [256, 256])
    };
    assert!(!streamed.streams());
}

#[test]
fn reversed_bounds_hold_no_cells() {
    let reversed = World {
        bounds: [10, -10, -10, 10],
        ..world(CREATIVE_CUSTOM, [1, 1])
    };
    assert_eq!(reversed.cells(), 0);
    assert!(!reversed.streams());
    let both = World {
        bounds: [100, -100, 100, -100],
        ..reversed
    };
    assert_eq!(both.cells(), 0, "two negative sides make no positive area");
}

#[test]
fn the_line_says_the_size_and_the_cells() {
    assert_eq!(
        streamed_line(world(CREATIVE_CUSTOM, [256, 256])),
        "big maps: a 256 x 256 world (65536 cells, past 1024): its ground loads round the player, not all at once"
    );
}

// A function framed as the world settings builder is at its site: the settings in rdi, the builder's frame in rbp,
// rsp 16-aligned, then the game's rip-relative compare of a qword and its jne, and labels that record which path ran
// and what rsp, rdi and rbp held. It unwinds with this binary's unwind data, as the builder does with the exe's.
global_asm!(
    ".globl retrofit_streamed_fake",
    ".globl retrofit_streamed_fake_site",
    ".globl retrofit_streamed_fake_end",
    ".p2align 4",
    "retrofit_streamed_fake:",
    ".seh_proc retrofit_streamed_fake",
    "push rbp",
    ".seh_pushreg rbp",
    "push rdi",
    ".seh_pushreg rdi",
    "push rbx",
    ".seh_pushreg rbx",
    "sub rsp, 0x20",
    ".seh_stackalloc 0x20",
    ".seh_endprologue",
    "mov rbx, rcx",
    "lea rdi, [rcx + {settings}]",
    "lea rbp, [rcx + {frame}]",
    "mov qword ptr [rbx + {rsp_at_site}], rsp",
    "retrofit_streamed_fake_site:",
    "cmp qword ptr [rip + {compared}], 0",
    "retrofit_streamed_fake_end:",
    "jne 1f",
    "mov qword ptr [rbx + {path}], 2",
    "jmp 2f",
    "1:",
    "mov qword ptr [rbx + {path}], 1",
    "2:",
    "mov qword ptr [rbx + {rsp_at_label}], rsp",
    "mov qword ptr [rbx + {rdi_at_label}], rdi",
    "mov qword ptr [rbx + {rbp_at_label}], rbp",
    "add rsp, 0x20",
    "pop rbx",
    "pop rdi",
    "pop rbp",
    "ret",
    ".seh_endproc",
    settings = const std::mem::offset_of!(Run, settings),
    frame = const std::mem::offset_of!(Run, frame),
    path = const std::mem::offset_of!(Run, path),
    rsp_at_site = const std::mem::offset_of!(Run, rsp_at_site),
    rsp_at_label = const std::mem::offset_of!(Run, rsp_at_label),
    rdi_at_label = const std::mem::offset_of!(Run, rdi_at_label),
    rbp_at_label = const std::mem::offset_of!(Run, rbp_at_label),
    compared = sym COMPARED,
);

// The patched fake's `decide`: records rsp as the stub's call left it, then calls the real one with the stack as is.
global_asm!(
    ".globl retrofit_streamed_test_decide",
    "retrofit_streamed_test_decide:",
    "mov qword ptr [rip + {entry}], rsp",
    "jmp {decide}",
    entry = sym ENTRY_RSP,
    decide = sym decide,
);

unsafe extern "C" {
    fn retrofit_streamed_fake(run: *mut Run);
    fn retrofit_streamed_test_decide(settings: *mut u8, frame: *const u8);
    static retrofit_streamed_fake_site: u8;
    static retrofit_streamed_fake_end: u8;
}

/// The qword the fake's compare tests, and the game mode its patched builder reads.
static COMPARED: AtomicU64 = AtomicU64::new(0);
static FAKE_MODE: AtomicU32 = AtomicU32::new(0);
/// rsp at `decide`'s entry, the last time the stub called it.
static ENTRY_RSP: AtomicUsize = AtomicUsize::new(0);
/// rsp at the fake's site, the last time it ran.
static RSP_AT_SITE: AtomicU64 = AtomicU64::new(0);

/// The fake's frame at its site: 0x20 bytes of locals, three saved registers and the return address.
const FAKE_FRAME: usize = 0x20 + 3 * 8 + 8;
const SAVED_RBX: usize = 0x20;
const SAVED_RDI: usize = 0x28;
const SAVED_RBP: usize = 0x30;
const RETURN: usize = 0x38;
/// Where each of the stub's instructions starts, by `assemble`'s constants: frame 1's sub, its three moves and call,
/// its add, then frame 2's move, compare and jump.
const INSTRUCTIONS: [usize; 9] = [0, 4, 7, 10, 20, 22, 26, 36, 40];

const NONZERO: u64 = 1;
const ZERO: u64 = 2;

#[repr(C)]
struct Run {
    settings: [u8; 0x30],
    frame: [u8; 0x130],
    path: u64,
    rsp_at_site: u64,
    rsp_at_label: u64,
    rdi_at_label: u64,
    rbp_at_label: u64,
}

/// What the fake left behind: the static byte and the path its jne took.
fn run(world: World, compared: u64) -> (bool, u64) {
    FAKE_MODE.store(world.mode, Ordering::SeqCst);
    COMPARED.store(compared, Ordering::SeqCst);
    let mut run = Box::new(Run {
        settings: [0; 0x30],
        frame: [0; 0x130],
        path: 0,
        rsp_at_site: 0,
        rsp_at_label: 0,
        rdi_at_label: 0,
        rbp_at_label: 0,
    });
    for (index, bound) in world.bounds.iter().enumerate() {
        let at = settings::BOUNDS + 4 * index;
        run.settings[at..at + 4].copy_from_slice(&bound.to_le_bytes());
    }
    run.settings[settings::STATIC] = u8::from(world.is_static);
    run.frame[SCRIPT_GAVE_STATIC as usize] = u8::from(world.script_gave_static);
    let (settings_before, frame_before) = (run.settings, run.frame);
    // SAFETY: the fake reads and writes only `run`; its frame is its own.
    unsafe { retrofit_streamed_fake(&mut *run) };
    assert_eq!(run.rsp_at_label, run.rsp_at_site, "the stack as it was");
    RSP_AT_SITE.store(run.rsp_at_site, Ordering::SeqCst);
    assert_eq!(run.rdi_at_label as usize, run.settings.as_ptr() as usize);
    assert_eq!(run.rbp_at_label as usize, run.frame.as_ptr() as usize);
    let mut rest = run.settings;
    rest[settings::STATIC] = settings_before[settings::STATIC];
    assert_eq!(rest, settings_before, "every setting but the static byte");
    assert_eq!(run.frame, frame_before, "the builder's frame");
    (run.settings[settings::STATIC] != 0, run.path)
}

/// The fake's compare as assembled. Read once: the patch test leaves its jump there for good, and a test on another
/// thread reading the site afterwards would see the jump. The patch test reads it before patching, so the first read
/// always sees the compare.
fn fake_site() -> Site {
    static SITE: OnceLock<Vec<u8>> = OnceLock::new();
    let bytes = SITE.get_or_init(|| {
        // SAFETY: two labels of the fake around its compare, in this binary's code; no patch is there yet (above).
        unsafe {
            let start = &raw const retrofit_streamed_fake_site;
            let end = &raw const retrofit_streamed_fake_end;
            std::slice::from_raw_parts(start, end as usize - start as usize).to_vec()
        }
    });
    Site {
        rva: 0,
        bytes: bytes.clone(),
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn the_fake_holds_the_games_compare_on_every_known_build() {
    let fake = fake_site();
    assert_eq!(fake.bytes.len(), SETTINGS_DONE_LEN);
    for exe in stored() {
        let game = &exe.streamed_terrain().settings_done;
        // The displacements differ between the fake and the game; compare everything else.
        assert_eq!(fake.bytes[..3], game.bytes[..3], "{}", exe.version);
        assert_eq!(fake.bytes[7..], game.bytes[7..], "{}", exe.version);
    }
}

// # Safety
// The fake's site holds its compare of COMPARED, and nothing runs the fake meanwhile.
unsafe fn install_on_fake(at: usize, site: &Site) -> Result<Range<usize>, InstallError> {
    // SAFETY: the caller's contract; FAKE_MODE is a dword, and the test's decide calls `decide`.
    unsafe {
        install_at(
            at,
            &site.bytes,
            FAKE_MODE.as_ptr() as usize,
            COMPARED.as_ptr() as usize,
            retrofit_streamed_test_decide as *const () as usize,
        )
    }
}

#[test]
fn the_stub_calls_decide_from_its_one_allocating_frame_then_replays_the_compare() {
    let (decide, compared, resume) = (0x1111_2222_3333_4444, 0x5555_6666_7777_8888, 0x0a0b_0c0d);
    let (code, [call, replay]) = assemble(decide, compared, resume);
    assert_eq!(call.range, 0..INSTRUCTIONS[6]);
    assert_eq!(replay.range, INSTRUCTIONS[6]..code.len());
    assert_eq!(
        call.allocation
            .map(|allocation| (allocation.ends_at, allocation.bytes)),
        Some((INSTRUCTIONS[1] as u8, HOME_SPACE))
    );
    assert!(replay.allocation.is_none());
    assert_eq!(code[..INSTRUCTIONS[1]], [0x48, 0x83, 0xec, 0x20]);
    assert_eq!(
        code[INSTRUCTIONS[1]..INSTRUCTIONS[3]],
        [MOV_RCX_RDI, MOV_RDX_RBP].concat()
    );
    assert_eq!(
        code[INSTRUCTIONS[3] + 2..INSTRUCTIONS[4]],
        decide.to_le_bytes()
    );
    assert_eq!(code[INSTRUCTIONS[4]..INSTRUCTIONS[5]], [0xff, 0xd0]);
    assert_eq!(
        code[INSTRUCTIONS[5]..INSTRUCTIONS[6]],
        [0x48, 0x83, 0xc4, 0x20]
    );
    assert_eq!(
        code[INSTRUCTIONS[6] + 2..INSTRUCTIONS[7]],
        compared.to_le_bytes()
    );
    assert_eq!(code[INSTRUCTIONS[7]..INSTRUCTIONS[8]], CMP_QWORD_AT_RAX_0);
    assert_eq!(code[INSTRUCTIONS[8]..], jump_to(resume));
}

// A single test, because the patch is permanent and another test would race it.
#[test]
fn past_1024_cells_a_world_builder_world_loses_static_terrain_and_the_compare_still_decides() {
    let big = world(CREATIVE_CUSTOM, [256, 256]);
    let small = world(CREATIVE_CUSTOM, [32, 32]);
    for compared in [0, 7] {
        let path = if compared == 0 { ZERO } else { NONZERO };
        assert_eq!(run(big, compared), (true, path), "unpatched, {compared}");
    }
    let site = fake_site();
    let at = &raw const retrofit_streamed_fake_site as usize;
    // SAFETY: the fake's site holds its compare of COMPARED; nothing runs the fake meanwhile.
    let code = unsafe { install_on_fake(at, &site) }.expect("installed");
    assert!(!code.is_empty());
    for compared in [0, 7] {
        let path = if compared == 0 { ZERO } else { NONZERO };
        assert_eq!(run(big, compared), (false, path), "big, {compared}");
        assert_eq!(
            ENTRY_RSP.load(Ordering::SeqCst) as u64,
            RSP_AT_SITE.load(Ordering::SeqCst) - u64::from(HOME_SPACE) - 8,
            "decide's entry: the home space and the return address below the builder's rsp, 16-aligned less 8"
        );
        assert_eq!(run(small, compared), (true, path), "small, {compared}");
    }
    let script = World {
        script_gave_static: true,
        ..big
    };
    assert_eq!(run(script, 0), (true, ZERO), "the script's own choice");
    assert_eq!(
        run(world(SURVIVAL, [256, 256]), 0),
        (true, ZERO),
        "another mode"
    );

    unwinding_from_every_instruction_of_the_stub_leaves_the_fake_for_its_caller(code.start);

    give_back();
    assert_eq!(run(big, 7), (true, NONZERO), "given back");
    // SAFETY: as above.
    let again = unsafe { install_on_fake(at, &site) }
        .expect_err("it jumps already")
        .to_string();
    assert!(
        again.ends_with(&format!("already jumps to {:#x}", code.start)),
        "{again}"
    );
    assert!(
        !STREAMED.load(Ordering::SeqCst),
        "a refused jump takes back the store before it"
    );
}

// Unwinds through the stub as an exception would, on a stack laid out as the fake's frame at its site: out of frame 1
// by its home space, then by the fake's own unwind codes, which the stub's chain to. Every instruction except the
// last: RtlVirtualUnwind treats a `jmp [rip]` as an epilogue's tail jump and pops a return address from rsp (here 0),
// as it would for any stub that ends in `jump_to`. No exception can be raised there, since the jump only reads the
// stub's own page; only a sampling stack walk could stop on it.
fn unwinding_from_every_instruction_of_the_stub_leaves_the_fake_for_its_caller(stub: usize) {
    const TOP: usize = 0x40;
    let mut stack = [0u64; 24];
    stack[(TOP + SAVED_RBX) / 8] = 0xbbbb_0000_0000_0001;
    stack[(TOP + SAVED_RDI) / 8] = 0xbbbb_0000_0000_0002;
    stack[(TOP + SAVED_RBP) / 8] = 0xbbbb_0000_0000_0003;
    stack[(TOP + RETURN) / 8] = 0xcccc_0000_0000_0004;
    let at_site = stack.as_mut_ptr() as usize + TOP;
    let (_tail_jump, rest) = INSTRUCTIONS.split_last().expect("nine instructions");
    for &offset in rest {
        let allocated = (INSTRUCTIONS[1]..INSTRUCTIONS[6]).contains(&offset);
        let rsp = if allocated {
            at_site - usize::from(HOME_SPACE)
        } else {
            at_site
        };
        let context = unwound(stub + offset, rsp);
        assert_eq!(
            context.Rip, 0xcccc_0000_0000_0004,
            "offset {offset}: return address"
        );
        assert_eq!(
            context.Rsp,
            (at_site + FAKE_FRAME) as u64,
            "offset {offset}: rsp"
        );
        assert_eq!(context.Rbx, 0xbbbb_0000_0000_0001, "offset {offset}: rbx");
        assert_eq!(context.Rdi, 0xbbbb_0000_0000_0002, "offset {offset}: rdi");
        assert_eq!(context.Rbp, 0xbbbb_0000_0000_0003, "offset {offset}: rbp");
    }
}
