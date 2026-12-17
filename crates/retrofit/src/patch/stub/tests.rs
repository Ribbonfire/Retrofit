use std::arch::global_asm;
use std::mem;

use super::test_unwind::unwound;
use super::*;

// A function framed the way the game's are: two saved registers and 0x28 bytes of locals, described by SEH
// directives so that its unwind data lands in .pdata. Nothing calls it; the tests unwind as if from inside it.
global_asm!(
    ".globl retrofit_stub_test_framed_body",
    ".p2align 4",
    "retrofit_stub_test_framed:",
    ".seh_proc retrofit_stub_test_framed",
    "push rbx",
    ".seh_pushreg rbx",
    "push rbp",
    ".seh_pushreg rbp",
    "sub rsp, 0x28",
    ".seh_stackalloc 0x28",
    ".seh_endprologue",
    "retrofit_stub_test_framed_body:",
    "nop",
    "add rsp, 0x28",
    "pop rbp",
    "pop rbx",
    "ret",
    ".seh_endproc",
);

// A leaf function, which MSVC leaves without unwind data: no SEH directives, so nothing of it lands in .pdata.
global_asm!(
    ".globl retrofit_stub_test_leaf",
    ".p2align 4",
    "retrofit_stub_test_leaf:",
    "mov eax, 7",
    "ret",
);

unsafe extern "C" {
    static retrofit_stub_test_framed_body: u8;
    static retrofit_stub_test_leaf: u8;
}

fn framed_body() -> usize {
    &raw const retrofit_stub_test_framed_body as usize
}

fn leaf() -> usize {
    &raw const retrofit_stub_test_leaf as usize
}

// The framed function's locals, and the slots above them.
const LOCALS: usize = 0x28;
const SAVED_RBP: usize = LOCALS;
const SAVED_RBX: usize = LOCALS + 8;
const RETURN: usize = LOCALS + 16;
const FRAME: usize = LOCALS + 24;

// A stub shaped like the formation thunk: an allocated part around a call-sized middle, then a part on the
// jumped-from function's stack that leaves through `jmp rax`.
const STUB: [u8; 13] = [
    0x48, 0x83, 0xec, 0x20, // sub rsp, 0x20
    0x90, // nop
    0x48, 0x83, 0xc4, 0x20, // add rsp, 0x20
    0x84, 0xc0, // test al, al
    0xff, 0xe0, // jmp rax
];
const ALLOCATED: Range<usize> = 0..9;

fn stub_frames() -> [Frame; 2] {
    [
        Frame {
            range: ALLOCATED,
            allocation: Some(Allocation {
                ends_at: 4,
                bytes: 0x20,
            }),
        },
        Frame {
            range: ALLOCATED.end..STUB.len(),
            allocation: None,
        },
    ]
}

#[test]
fn a_published_stub_runs_and_its_parts_chain_to_the_jumped_from_function() {
    // mov eax, 42; ret
    let code = [0xb8, 0x2a, 0x00, 0x00, 0x00, 0xc3];
    let frames = [Frame {
        range: 0..code.len(),
        allocation: None,
    }];
    // SAFETY: the framed function's body is in this test binary's code, and nothing jumps from it to the stub.
    let stub =
        unsafe { publish(&code, &frames, JumpedFrom::Body(framed_body())) }.expect("published");
    // SAFETY: the stub's code is `mov eax, 42; ret`, a function with this signature.
    let run = unsafe { mem::transmute::<usize, extern "C" fn() -> u32>(stub) };
    assert_eq!(run(), 42);

    let (framed_base, framed_entry) = covering_entry(framed_body()).expect("framed has .pdata");
    let (stub_base, stub_entry) = covering_entry(stub).expect("the stub's table is registered");
    assert_eq!(
        stub_base, framed_base,
        "entries relative to the jumped-from image"
    );
    assert_eq!(stub_entry.BeginAddress as usize, stub - stub_base);
    assert_eq!(
        stub_entry.EndAddress as usize,
        stub - stub_base + code.len()
    );
    // SAFETY: both union fields are the same u32.
    let info = stub_base + unsafe { stub_entry.Anonymous.UnwindData } as usize;
    // SAFETY: the unwind information publish wrote, inside the stub's page.
    let info = unsafe { std::slice::from_raw_parts(info as *const u8, UNWIND_INFO_LEN) };
    assert_eq!(info[..4], [0x21, 0, 0, 0], "version 1, chained, no codes");
    assert_eq!(
        info[4..16],
        entry_bytes(&framed_entry),
        "the chained entry right after the header"
    );
}

// Every instruction offset in STUB, paired with rsp at that instruction when rsp at the first one is `rsp_at_entry`.
fn stub_instructions(rsp_at_entry: usize) -> [(usize, usize); 5] {
    [
        (0, rsp_at_entry),
        (4, rsp_at_entry - 0x20),
        (5, rsp_at_entry - 0x20),
        (9, rsp_at_entry),
        (11, rsp_at_entry),
    ]
}

#[test]
fn unwinding_from_every_instruction_of_the_stub_reaches_the_jumped_from_functions_caller() {
    // SAFETY: as above; the stub is only unwound through, never run.
    let stub = unsafe { publish(&STUB, &stub_frames(), JumpedFrom::Body(framed_body())) }
        .expect("published");
    // The framed function's rsp, 64 bytes into a stack that holds its whole frame.
    const TOP: usize = 64;
    let mut stack = [0u64; 32];
    stack[(TOP + SAVED_RBP) / 8] = 0xbbbb_0000_0000_0001;
    stack[(TOP + SAVED_RBX) / 8] = 0xbbbb_0000_0000_0002;
    stack[(TOP + RETURN) / 8] = 0xcccc_0000_0000_0003;
    let frame_top = stack.as_mut_ptr() as usize + TOP;

    for (offset, rsp) in stub_instructions(frame_top) {
        let context = unwound(stub + offset, rsp);
        assert_eq!(
            context.Rip, 0xcccc_0000_0000_0003,
            "offset {offset}: return address"
        );
        assert_eq!(
            context.Rsp,
            (frame_top + FRAME) as u64,
            "offset {offset}: rsp"
        );
        assert_eq!(context.Rbp, 0xbbbb_0000_0000_0001, "offset {offset}: rbp");
        assert_eq!(context.Rbx, 0xbbbb_0000_0000_0002, "offset {offset}: rbx");
    }
}

#[test]
fn a_stub_for_a_leaf_entry_is_a_function_of_its_own_in_the_leafs_image() {
    // mov eax, 42; ret
    let code = [0xb8, 0x2a, 0x00, 0x00, 0x00, 0xc3];
    let frames = [Frame {
        range: 0..code.len(),
        allocation: None,
    }];
    // SAFETY: the leaf's entry is in this test binary's code, and nothing jumps from it to the stub.
    let stub =
        unsafe { publish(&code, &frames, JumpedFrom::LeafEntry(leaf())) }.expect("published");
    // SAFETY: the stub's code is `mov eax, 42; ret`, a function with this signature.
    let run = unsafe { mem::transmute::<usize, extern "C" fn() -> u32>(stub) };
    assert_eq!(run(), 42);

    let (framed_base, _) = covering_entry(framed_body()).expect("framed has .pdata");
    let (stub_base, stub_entry) = covering_entry(stub).expect("the stub's table is registered");
    assert_eq!(
        stub_base, framed_base,
        "entries relative to the leaf's image"
    );
    // SAFETY: both union fields are the same u32.
    let info = stub_base + unsafe { stub_entry.Anonymous.UnwindData } as usize;
    // SAFETY: the unwind information publish wrote, inside the stub's page.
    let info = unsafe { std::slice::from_raw_parts(info as *const u8, 4) };
    assert_eq!(info, [0x01, 0, 0, 0], "version 1, not chained, no codes");
}

#[test]
fn unwinding_from_every_instruction_of_a_leaf_stub_returns_to_the_leafs_caller() {
    // SAFETY: as above; the stub is only unwound through, never run.
    let stub = unsafe { publish(&STUB, &stub_frames(), JumpedFrom::LeafEntry(leaf())) }
        .expect("published");
    // The leaf's entry rsp, 64 bytes into a stack whose top slot holds the caller's return address.
    const TOP: usize = 64;
    let mut stack = [0u64; 16];
    stack[TOP / 8] = 0xcccc_0000_0000_0004;
    let entry_rsp = stack.as_mut_ptr() as usize + TOP;

    for (offset, rsp) in stub_instructions(entry_rsp) {
        let context = unwound(stub + offset, rsp);
        assert_eq!(
            context.Rip, 0xcccc_0000_0000_0004,
            "offset {offset}: return address"
        );
        assert_eq!(context.Rsp, (entry_rsp + 8) as u64, "offset {offset}: rsp");
    }
}

#[test]
fn a_leaf_entry_with_unwind_data_or_outside_any_image_is_refused() {
    let code = [0xc3];
    let frames = [Frame {
        range: 0..1,
        allocation: None,
    }];
    // SAFETY: refused before anything is published.
    let framed = unsafe { publish(&code, &frames, JumpedFrom::LeafEntry(framed_body())) };
    assert!(matches!(framed, Err(PublishError::NotLeaf)), "{framed:?}");
    let heap = Box::new(0u64);
    // SAFETY: as above.
    let nowhere = unsafe {
        publish(
            &code,
            &frames,
            JumpedFrom::LeafEntry(&raw const *heap as usize),
        )
    };
    assert!(matches!(nowhere, Err(PublishError::NoImage)), "{nowhere:?}");
}

#[test]
fn stubs_published_at_once_from_many_threads_all_find_room() {
    const THREADS: usize = 16;
    let start = std::sync::Barrier::new(THREADS);
    let code = [0xc3];
    std::thread::scope(|scope| {
        let published: Vec<_> = (0..THREADS)
            .map(|_| {
                scope.spawn(|| {
                    let frames = [Frame {
                        range: 0..1,
                        allocation: None,
                    }];
                    start.wait();
                    // SAFETY: the framed function's body, in this test binary's code; the stub is never run.
                    unsafe { publish(&code, &frames, JumpedFrom::Body(framed_body())) }
                })
            })
            .collect();
        for thread in published {
            let result = thread.join().expect("the thread ran");
            assert!(result.is_ok(), "{result:?}");
        }
    });
}

#[test]
fn a_near_stub_lies_within_a_rel32_of_the_image() {
    // mov eax, 42; ret
    let code = [0xb8, 0x2a, 0x00, 0x00, 0x00, 0xc3];
    let frames = [Frame {
        range: 0..code.len(),
        allocation: None,
    }];
    // SAFETY: as in the first test; nothing jumps from the framed body to the stub.
    let stub =
        unsafe { publish(&code, &frames, JumpedFrom::NearBody(framed_body())) }.expect("published");
    let (image_base, _) = covering_entry(framed_body()).expect("framed has .pdata");
    assert!(
        (image_base..image_base + NEAR_REACH).contains(&stub),
        "{stub:#x} past {image_base:#x}"
    );
    assert!(i32::try_from(stub.abs_diff(framed_body())).is_ok());
    // SAFETY: the stub's code is `mov eax, 42; ret`, a function with this signature.
    let run = unsafe { mem::transmute::<usize, extern "C" fn() -> u32>(stub) };
    assert_eq!(run(), 42);
}

#[test]
fn frames_that_do_not_describe_the_code_are_refused() {
    let allocated = |ends_at, bytes| Some(Allocation { ends_at, bytes });
    let cases: [(&str, Vec<Frame>); 6] = [
        (
            "a gap",
            vec![
                Frame {
                    range: 0..4,
                    allocation: None,
                },
                Frame {
                    range: 5..STUB.len(),
                    allocation: None,
                },
            ],
        ),
        (
            "short of the end",
            vec![Frame {
                range: 0..STUB.len() - 1,
                allocation: None,
            }],
        ),
        (
            "an empty frame",
            vec![
                Frame {
                    range: 0..0,
                    allocation: None,
                },
                Frame {
                    range: 0..STUB.len(),
                    allocation: None,
                },
            ],
        ),
        (
            "another allocation than the code's",
            vec![Frame {
                range: 0..STUB.len(),
                allocation: allocated(4, 0x28),
            }],
        ),
        (
            "an allocation that is not where the code has it",
            vec![Frame {
                range: 0..STUB.len(),
                allocation: allocated(5, 0x20),
            }],
        ),
        (
            "an allocation past its frame",
            vec![
                Frame {
                    range: 0..3,
                    allocation: allocated(4, 0x20),
                },
                Frame {
                    range: 3..STUB.len(),
                    allocation: None,
                },
            ],
        ),
    ];
    for (case, frames) in cases {
        assert!(
            matches!(check_frames(&STUB, &frames), Err(PublishError::BadFrames)),
            "{case}"
        );
    }
    assert!(check_frames(&STUB, &stub_frames()).is_ok());
    assert!(matches!(
        check_frames(&[], &[]),
        Err(PublishError::BadFrames)
    ));
}
