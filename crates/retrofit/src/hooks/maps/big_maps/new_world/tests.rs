use std::ffi::CStr;
use std::sync::atomic::Ordering;
use std::sync::{Mutex as StdMutex, PoisonError};

use super::*;
use crate::game::build::{ROW_STEP, ROW_TOP};
use crate::hooks::maps::size_row::fakes::{
    self, BUTTON, CLIENT, NO_CLIENT, WRONG_HEIGHT, seen, set_text, set_unreadable, window,
};
use crate::hooks::maps::size_row::{
    CENTRE, FILL_COLOUR, NOTE_COLOUR, PAST_COLOUR, Past, Read, Side,
};

const WORLD: usize = 0x3071d;
/// Size of the stand-in editor: its bounds, its world and the window it holds.
const EDITOR_LEN: usize = EDITOR_WINDOW + 8;

/// The sizes passed on to the game's NewWorld, and the world resets: world, first cell, one past the last cell.
static GAMES: StdMutex<Vec<i32>> = StdMutex::new(Vec::new());
static RESETS: StdMutex<Vec<(usize, u64, u64)>> = StdMutex::new(Vec::new());

unsafe extern "C-unwind" fn fake_new_world(_editor: *mut u8, size: i32) {
    games().push(size);
}

unsafe extern "C-unwind" fn fake_reset(world: *mut c_void, least: u64, past: u64) {
    resets().push((world as usize, least, past));
}

fn games() -> std::sync::MutexGuard<'static, Vec<i32>> {
    GAMES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn resets() -> std::sync::MutexGuard<'static, Vec<(usize, u64, u64)>> {
    RESETS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn install_fakes() {
    let _ = HOOK.set(Hook {
        row: fakes::row(),
        new_world: fake_new_world,
        reset_world: fake_reset,
    });
}

// The eighth button-maker call, as the constructor makes it after seven buttons. Returns the button and the count
// after the call.
fn eighth_call(window: &mut fakes::Window) -> (*mut c_void, i32) {
    window.call(last_button, 7, c"32 x 32", 32)
}

fn bounds_of(editor: &[u8; EDITOR_LEN]) -> [i32; 4] {
    // SAFETY: inside the test's editor.
    unsafe {
        editor
            .as_ptr()
            .add(editor::BOUNDS)
            .cast::<[i32; 4]>()
            .read_unaligned()
    }
}

// A single test, because HOOK and the boxes are process-wide.
#[test]
fn the_window_gets_a_row_of_sides_and_create_makes_the_world_they_say() {
    let _serial = fakes::serial();
    install_fakes();
    games().clear();
    resets().clear();
    let mut first = window(2, 7, 2);
    let (last, count) = eighth_call(&mut first);
    assert_eq!(
        last as usize,
        BUTTON + 7,
        "the game's own last button goes back to the constructor"
    );
    assert_eq!(count, 11, "its row, the sides', Create's and the note's");
    let made = std::mem::take(&mut seen().made);
    let top = ROW_TOP + 8 * ROW_STEP;
    let widget = |kind: &str, skin: &str, coord| (kind.to_owned(), skin.to_owned(), CLIENT, coord);
    assert_eq!(
        made,
        [
            widget("Widget", "WhiteSkin", [20, top, 68, 40]),
            widget("EditBox", "EditBoxEmpty", [20, top, 68, 40]),
            widget("TextBox", "TextBox", [88, top, 24, 40]),
            widget("Widget", "WhiteSkin", [112, top, 68, 40]),
            widget("EditBox", "EditBoxEmpty", [112, top, 68, 40]),
            widget("TextBox", "TextBox", [20, top + 2 * ROW_STEP, 160, 40]),
        ],
        "the row below the last button, as wide as one, each box over its fill, and the note below Create"
    );
    let row = KEPT.boxes().expect("the row's boxes");
    let fills = std::mem::take(&mut seen().fills);
    assert_eq!(fills.len(), 2, "{fills:?}");
    assert!(
        fills.iter().all(|&(_, colour)| colour == FILL_COLOUR),
        "both fills in the buttons' grey: {fills:?}"
    );
    assert_eq!(
        std::mem::take(&mut seen().fonts),
        [
            (row.width, "SM_LabelTiny".to_owned()),
            (row.height, "SM_LabelTiny".to_owned())
        ],
        "each box's own setFontName, through its vtable"
    );
    assert_eq!(
        std::mem::take(&mut seen().aligns),
        [(row.width, CENTRE), (row.height, CENTRE)]
    );
    assert_eq!(
        std::mem::take(&mut seen().buttons),
        [
            ("32 x 32".to_owned(), 32, 7),
            ("Create".to_owned(), CUSTOM_SIZE, 9)
        ]
    );
    let captions = std::mem::take(&mut seen().captions);
    for (widget, text) in [(row.width, "64"), (row.height, "64")] {
        assert!(
            captions.contains(&(widget, text.to_owned())),
            "{captions:?}"
        );
    }
    assert!(captions.iter().any(|(_, text)| text == "x"));
    // The constructor pushes the button it is given; Create went into the spare capacity.
    assert!(seen().grown.is_empty());
    // SAFETY: the vector's end and its last slot, inside the window's slots.
    let pushed = unsafe { (first.bytes[3] as *const usize).sub(1).read() };
    assert_eq!(pushed, BUTTON + 9);

    let mut full = window(2, 7, 0);
    let end = full.end();
    let _ = eighth_call(&mut full);
    assert_eq!(
        seen().grown,
        [(end, BUTTON + 9)],
        "a full vector grows through the game's own push, at its end"
    );
    let row = KEPT.boxes().expect("the second window's boxes");
    seen().buttons.clear();
    seen().captions.clear();

    let mut editor = [0u8; EDITOR_LEN];
    editor[CORE..CORE + 8].copy_from_slice(&WORLD.to_le_bytes());
    let keeps = |window: usize, editor: &mut [u8; EDITOR_LEN]| {
        editor[EDITOR_WINDOW..].copy_from_slice(&window.to_le_bytes());
    };
    keeps(row.window, &mut editor);
    let editor_at = editor.as_mut_ptr();
    // SAFETY: the next frame of the stand-in editor, which keeps the test's live window.
    let next_frame = || unsafe { frame(editor_at) };
    // SAFETY: the detour with HOOK's fakes and a stand-in editor.
    unsafe { make_world(editor_at, 16) };
    assert_eq!(*games(), [16], "the game's own sizes go to NewWorld");
    assert!(resets().is_empty());

    // A side typed in one box is copied to the other on the next frame, in either direction, and only once.
    next_frame();
    assert!(seen().captions.is_empty(), "two boxes that agree");
    set_text(row.width, "40");
    next_frame();
    assert_eq!(
        std::mem::take(&mut seen().captions),
        [(row.height, "40".to_owned())]
    );
    set_text(row.height, "7");
    next_frame();
    assert_eq!(
        std::mem::take(&mut seen().captions),
        [(row.width, "7".to_owned())]
    );
    next_frame();
    assert!(seen().captions.is_empty());

    // Typed, then Create before any frame: the side is copied to the other box first, then the square is made.
    set_text(row.width, "60");
    // SAFETY: as above.
    unsafe { make_world(editor_at, CUSTOM_SIZE) };
    assert_eq!(*games(), [16], "Create's never reaches the game's");
    assert_eq!(
        resets().pop(),
        Some((WORLD, pack([-30, -30]), pack([30, 30])))
    );
    assert_eq!(bounds_of(&editor), [-30, 30, -30, 30]);
    let note_text = |text: &CStr| (row.note, text.to_str().expect("ASCII").to_owned());
    assert_eq!(
        std::mem::take(&mut seen().captions),
        [
            (row.height, "60".to_owned()),
            (row.width, "60".to_owned()),
            (row.height, "60".to_owned()),
            note_text(NOTE)
        ],
        "the side shown in the height, both written back, and the note says the limits"
    );
    seen().colours.clear();

    // Both boxes typed since the last frame: the width wins, and spaces around a number still read as that number.
    set_text(row.width, " 60");
    set_text(row.height, "200");
    // SAFETY: as above.
    unsafe { make_world(editor_at, CUSTOM_SIZE) };
    assert_eq!(
        resets().pop(),
        Some((WORLD, pack([-30, -30]), pack([30, 30])))
    );
    seen().captions.clear();
    seen().colours.clear();

    // An unreadable box falls back to the window's default, two different sides make no world and the note explains
    // in white. The default is written back, the width is then copied over it, and the window returns next frame.
    set_text(row.width, "40");
    set_unreadable(row.height);
    // SAFETY: as above.
    unsafe { make_world(editor_at, CUSTOM_SIZE) };
    assert!(resets().is_empty(), "no world that is not square");
    assert_eq!(*games(), [16]);
    assert_eq!(bounds_of(&editor), [-30, 30, -30, 30], "the world kept");
    assert_eq!(
        std::mem::take(&mut seen().captions),
        [
            (row.width, "40".to_owned()),
            (row.height, "64".to_owned()),
            (row.height, "40".to_owned()),
            note_text(&size_row::refusal_note(Refusal::Unequal, LIMITS))
        ]
    );
    assert_eq!(
        std::mem::take(&mut seen().colours),
        [(row.note, PAST_COLOUR)]
    );
    next_frame();
    assert_eq!(
        std::mem::take(&mut seen().shown),
        [full.bytes[0], full.bytes[1]]
    );
    assert!(seen().captions.is_empty());

    // Over 256: no world; both boxes hold 256, the note explains in white, and the window shows again next frame.
    set_text(row.width, "999");
    // SAFETY: as above.
    unsafe { make_world(editor_at, CUSTOM_SIZE) };
    assert!(resets().is_empty(), "no world of a side past 256");
    assert_eq!(*games(), [16]);
    assert_eq!(bounds_of(&editor), [-30, 30, -30, 30], "the world kept");
    assert_eq!(
        std::mem::take(&mut seen().captions),
        [
            (row.height, "999".to_owned()),
            (row.width, "256".to_owned()),
            (row.height, "256".to_owned()),
            note_text(&size_row::refusal_note(Refusal::Past(Past::Most), LIMITS))
        ]
    );
    assert_eq!(
        std::mem::take(&mut seen().colours),
        [(row.note, PAST_COLOUR)]
    );
    assert!(
        seen().shown.is_empty(),
        "not inside the click, which hides the window after"
    );
    next_frame();
    assert_eq!(
        std::mem::take(&mut seen().shown),
        [full.bytes[0], full.bytes[1]],
        "the window and the widget the click hides with it, through their own setVisible"
    );
    assert!(
        seen().captions.is_empty(),
        "the boxes written back agree with what was seen"
    );
    next_frame();
    assert!(seen().shown.is_empty(), "once");

    // Under 1, typed in the height: clamped to the lower limit.
    set_text(row.height, "0");
    // SAFETY: as above.
    unsafe { make_world(editor_at, CUSTOM_SIZE) };
    assert!(resets().is_empty());
    assert_eq!(
        std::mem::take(&mut seen().captions),
        [
            (row.width, "0".to_owned()),
            (row.width, "1".to_owned()),
            (row.height, "1".to_owned()),
            note_text(&size_row::refusal_note(Refusal::Past(Past::Least), LIMITS))
        ]
    );
    seen().colours.clear();

    // Create again with a side within the limits: the world is made and the note goes back to the limits in grey.
    set_text(row.height, "256");
    // SAFETY: as above.
    unsafe { make_world(editor_at, CUSTOM_SIZE) };
    assert_eq!(
        resets().pop(),
        Some((WORLD, pack([-128, -128]), pack([128, 128])))
    );
    assert_eq!(bounds_of(&editor), [-128, 128, -128, 128]);
    assert_eq!(
        std::mem::take(&mut seen().captions).last(),
        Some(&note_text(NOTE))
    );
    assert_eq!(
        std::mem::take(&mut seen().colours),
        [(row.note, NOTE_COLOUR)]
    );
    next_frame();
    assert!(seen().shown.is_empty(), "a world made shows nothing again");

    // A refusal that was never shown is dropped when the next window is made.
    set_text(row.width, "300");
    // SAFETY: as above.
    unsafe { make_world(editor_at, CUSTOM_SIZE) };
    let _ = eighth_call(&mut window(2, 7, 2));
    let newer = KEPT.boxes().expect("the newer window's boxes");
    keeps(newer.window, &mut editor);
    // SAFETY: the frame of an editor that keeps the newer window.
    unsafe { frame(editor.as_ptr()) };
    assert!(seen().shown.is_empty());
    seen().captions.clear();
    seen().buttons.clear();

    // An editor holding another window: the boxes are left alone and forgotten, with their last seen values.
    set_text(newer.width, "5");
    // SAFETY: the frame of an editor that keeps the newer window.
    unsafe { frame(editor.as_ptr()) };
    assert_eq!(
        std::mem::take(&mut seen().captions),
        [(newer.height, "5".to_owned())]
    );
    set_text(newer.width, "6");
    keeps(0x5170, &mut editor);
    // SAFETY: the frame of an editor that keeps a window the boxes are not in.
    unsafe { frame(editor.as_ptr()) };
    assert!(seen().captions.is_empty(), "nothing written");
    assert!(KEPT.boxes().is_none());
    // SAFETY: as above; a null editor (none open) reads nothing.
    unsafe { frame(std::ptr::null()) };

    // A side typed in a new window's height before its first frame is used: the boxes are read as made.
    let _ = eighth_call(&mut window(2, 7, 2));
    let fresh = KEPT.boxes().expect("the fresh window's boxes");
    keeps(fresh.window, &mut editor);
    set_text(fresh.height, "7");
    // SAFETY: the detour with HOOK's fakes and the stand-in editor.
    unsafe { make_world(editor.as_mut_ptr(), CUSTOM_SIZE) };
    assert_eq!(resets().pop(), Some((WORLD, pack([-3, -3]), pack([4, 4]))));
    seen().captions.clear();
    seen().colours.clear();
    seen().buttons.clear();

    // A row that cannot be built whole is hidden, hands its row back and offers no Create.
    seen().made.clear();
    WRONG_HEIGHT.store(true, Ordering::Relaxed);
    let mut broken = window(2, 7, 2);
    let (_, count) = eighth_call(&mut broken);
    WRONG_HEIGHT.store(false, Ordering::Relaxed);
    assert_eq!(count, 8, "only the game's last button's row");
    assert!(
        KEPT.boxes().is_none(),
        "no boxes for a Create that is not there"
    );
    assert_eq!(
        seen().hidden.len(),
        5,
        "the width's fill and box, the x, the height's fill and the widget made in place of its box"
    );
    assert_eq!(
        std::mem::take(&mut seen().buttons),
        [("32 x 32".to_owned(), 32, 7)]
    );
    seen().captions.clear();
    // SAFETY: the detour with HOOK's fakes and the stand-in editor, which `keeps` has since written to.
    unsafe { make_world(editor.as_mut_ptr(), CUSTOM_SIZE) };
    assert_eq!(
        resets().pop(),
        Some((WORLD, pack([-32, -32]), pack([32, 32])))
    );
    assert!(seen().captions.is_empty(), "no boxes to write back to");

    NO_CLIENT.store(true, Ordering::Relaxed);
    seen().made.clear();
    let (_, count) = eighth_call(&mut window(2, 7, 2));
    NO_CLIENT.store(false, Ordering::Relaxed);
    assert_eq!(count, 8);
    assert!(seen().made.is_empty(), "nothing made without a client");
}

#[test]
fn a_vector2_goes_by_value_with_x_in_the_low_half() {
    assert_eq!(pack([-30, 100]), 0x0000_0064_ffff_ffe2);
    assert_eq!(pack([0, -1]), 0xffff_ffff_0000_0000);
}

fn sides(width: i32, height: i32) -> Sides {
    let side = |cells| Side {
        cells,
        read: Read::Number,
    };
    Sides {
        width: side(width),
        height: side(height),
    }
}

#[test]
fn the_bounds_are_the_games_for_its_own_sizes_and_hold_an_odd_side_whole() {
    assert_eq!(
        bounds(sides(32, 32)),
        ([-16, -16], [16, 16]),
        "NewWorld's 32"
    );
    assert_eq!(bounds(sides(2, 2)), ([-1, -1], [1, 1]));
    assert_eq!(bounds(sides(60, 200)), ([-30, -100], [30, 100]));
    assert_eq!(bounds(sides(1, 255)), ([0, -127], [1, 128]));
    assert_eq!(
        bounds(sides(256, 256)),
        ([-128, -128], [128, 128]),
        "the size checks' most"
    );
    for cells in 1..=MOST_CELLS {
        let (least, past) = bounds(sides(cells, cells));
        assert_eq!(past[0] - least[0], cells);
        assert!(least[0] >= -MOST_CELLS / 2 && past[0] <= MOST_CELLS / 2);
    }
}

#[test]
fn the_line_names_the_world_or_the_refusal() {
    assert_eq!(
        line(sides(60, 60)),
        "big maps: a new 60 x 60 world from the New World window"
    );
    assert_eq!(
        line(sides(60, 200)),
        "big maps: no world from the New World window, its sides 60 x 200 differ and only a square is made"
    );
    let odd = Sides {
        width: Side {
            cells: 256,
            read: Read::Clamped(Past::Most),
        },
        height: LIMITS.default_side(),
    };
    assert_eq!(
        line(odd),
        "big maps: no world from the New World window, a side was past 1..256; the boxes now hold 256 x 64; the width \
         was past 1..256, so 256; the height was no number, so 64"
    );
}
