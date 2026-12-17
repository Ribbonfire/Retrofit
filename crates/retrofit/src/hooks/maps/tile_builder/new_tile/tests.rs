use std::sync::{Mutex as StdMutex, PoisonError};

use super::*;
use crate::game::build::{ROW_STEP, ROW_TOP};
use crate::hooks::maps::size_row::fakes::{
    self, BUTTON, CLIENT, seen, set_text, set_unreadable, window,
};
use crate::hooks::maps::size_row::{PAST_COLOUR, Past};

const EDITOR: usize = 0x7113;
/// The second widget the fake getter returns for the window's widget.
static SHOWN_WITH: OnceLock<usize> = OnceLock::new();

/// The requests passed on to the game: the editor and the triple.
static REQUESTS: StdMutex<Vec<(usize, [i32; 3])>> = StdMutex::new(Vec::new());

unsafe extern "C-unwind" fn fake_request(editor: *mut c_void, size: *const [i32; 3]) {
    // SAFETY: the triple the code under test passes by pointer.
    requests().push((editor as usize, unsafe { size.read() }));
}

unsafe extern "C-unwind" fn fake_shown_with(_widget: *mut c_void) -> *mut c_void {
    *SHOWN_WITH.get().expect("set by the test") as *mut c_void
}

fn requests() -> std::sync::MutexGuard<'static, Vec<(usize, [i32; 3])>> {
    REQUESTS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn install_fakes(shown_with: usize) {
    let _ = SHOWN_WITH.set(shown_with);
    let _ = HOOK.set(Hook {
        row: fakes::row(),
        request: fake_request,
        shown_with: fake_shown_with,
    });
}

/// The list builder's five button-maker calls: the first four through the label detour, the last through its own.
fn make_window(window: &mut fakes::Window) -> i32 {
    for (row, (label, size)) in [(c"Small", 1), (c"Medium", 2), (c"Large", 4), (c"XL", 8)]
        .into_iter()
        .enumerate()
    {
        let _ = window.call(labelled_button, row as i32, label, size);
    }
    let (last, count) = window.call(last_button, 4, c"XXL", 16);
    assert_eq!(
        last as usize,
        BUTTON + 4,
        "the game's own last button goes back to the list builder"
    );
    count
}

/// The stand-in chain the frame reads: the state's TileEditor, the editor's GUI and the window the GUI holds.
struct Chain {
    state: Vec<u8>,
    editor: Vec<u8>,
    gui: Vec<u8>,
}

impl Chain {
    fn keeping(window: usize) -> Self {
        let mut chain = Self {
            state: vec![0; tile_editor_state::EDITOR + 8],
            editor: vec![0; tile_editor::GUI + 8],
            gui: vec![0; NEW_TILE_GUI_WINDOW + 8],
        };
        let editor = chain.editor.as_ptr() as usize;
        chain.state[tile_editor_state::EDITOR..].copy_from_slice(&editor.to_le_bytes());
        let gui = chain.gui.as_ptr() as usize;
        chain.editor[tile_editor::GUI..].copy_from_slice(&gui.to_le_bytes());
        chain.keep(window);
        chain
    }

    fn keep(&mut self, window: usize) {
        self.gui[NEW_TILE_GUI_WINDOW..].copy_from_slice(&window.to_le_bytes());
    }

    fn cut_gui(&mut self) {
        self.editor[tile_editor::GUI..].fill(0);
    }

    fn cut_editor(&mut self) {
        self.state[tile_editor_state::EDITOR..].fill(0);
    }

    fn frame(&self) {
        // SAFETY: the next frame of a stand-in state whose pointers lead into the chain's own buffers.
        unsafe { frame(self.state.as_ptr()) };
    }
}

fn ask(width: i32, height: i32) {
    let triple = [width, height, 0];
    // SAFETY: the detour with HOOK's fakes, as the click calls it.
    unsafe { request_tile(EDITOR as *mut c_void, &triple) };
}

// A single test, because HOOK and the boxes are process-wide.
#[test]
fn the_window_names_its_sizes_and_create_asks_for_the_tile_the_boxes_say() {
    let _serial = fakes::serial();
    requests().clear();
    // The window's own MyGUI widget, then the vector; the getter returns the second widget the click hides.
    let mut first = window(1, 0, 8);
    let second = window(1, 0, 0);
    install_fakes(second.bytes[0]);
    let count = make_window(&mut first);
    assert_eq!(count, 8, "five buttons, the sides, Create and the note");
    assert_eq!(
        std::mem::take(&mut seen().buttons),
        [
            ("1 x 1".to_owned(), 1, 0),
            ("2 x 2".to_owned(), 2, 1),
            ("4 x 4".to_owned(), 4, 2),
            ("8 x 8".to_owned(), 8, 3),
            ("16 x 16".to_owned(), 16, 4),
            ("Create".to_owned(), CUSTOM_SIZE, 6),
        ],
        "each of the game's sizes named as New World's are, and Create after the row of sides"
    );
    let top = ROW_TOP + 5 * ROW_STEP;
    let made = std::mem::take(&mut seen().made);
    assert_eq!(made.len(), 6, "{made:?}");
    assert_eq!(made[1].0, "EditBox");
    assert_eq!(
        (made[1].2, made[1].3[1]),
        (CLIENT, top),
        "the boxes below the last button"
    );
    assert_eq!(made[5].3[1], top + 2 * ROW_STEP, "the note below Create");
    let row = KEPT.boxes().expect("the row's boxes");
    let captions = std::mem::take(&mut seen().captions);
    for (widget, text) in [
        (row.width, "16"),
        (row.height, "16"),
        (row.note, "Square sides 1 to 64"),
    ] {
        assert!(
            captions.contains(&(widget, text.to_owned())),
            "{captions:?}"
        );
    }
    // SAFETY: the vector's end and its last slot, inside the window's slots.
    let pushed = unsafe { (first.end() as *const usize).sub(1).read() };
    assert_eq!(pushed, BUTTON + 6, "Create kept with the window's buttons");

    let mut chain = Chain::keeping(row.window);

    // The game's own sizes pass through untouched.
    ask(8, 8);
    assert_eq!(*requests(), [(EDITOR, [8, 8, 0])]);
    requests().clear();

    // A side typed in one box is copied to the other on the next frame, in either direction, and only once.
    chain.frame();
    assert!(seen().captions.is_empty(), "two boxes that agree");
    set_text(row.width, "32");
    chain.frame();
    assert_eq!(
        std::mem::take(&mut seen().captions),
        [(row.height, "32".to_owned())]
    );
    set_text(row.height, "5");
    chain.frame();
    assert_eq!(
        std::mem::take(&mut seen().captions),
        [(row.width, "5".to_owned())]
    );
    chain.frame();
    assert!(seen().captions.is_empty());

    // Both boxes typed before a frame: the width wins, and spaces around a number still read as that number.
    set_text(row.width, "64");
    set_text(row.height, " 64");
    ask(CUSTOM_SIZE, CUSTOM_SIZE);
    assert_eq!(*requests(), [(EDITOR, [64, 64, 0])]);
    requests().clear();
    assert_eq!(
        std::mem::take(&mut seen().captions),
        [
            (row.height, "64".to_owned()),
            (row.width, "64".to_owned()),
            (row.height, "64".to_owned()),
            (row.note, "Square sides 1 to 64".to_owned())
        ]
    );
    seen().colours.clear();

    // An unreadable box falls back to the window's default, two different sides make no tile and the note explains
    // in white. The width is then copied over the default, and the window returns next frame.
    set_text(row.width, "40");
    set_unreadable(row.height);
    ask(CUSTOM_SIZE, CUSTOM_SIZE);
    assert!(requests().is_empty(), "no tile that is not square");
    let unequal = size_row::refusal_note(Refusal::Unequal, LIMITS);
    assert_eq!(
        unequal.to_str(),
        Ok("Sides must be equal;\nonly squares are made")
    );
    assert_eq!(
        std::mem::take(&mut seen().captions),
        [
            (row.width, "40".to_owned()),
            (row.height, "16".to_owned()),
            (row.height, "40".to_owned()),
            (row.note, unequal.to_str().expect("ASCII").to_owned())
        ]
    );
    assert_eq!(
        std::mem::take(&mut seen().colours),
        [(row.note, PAST_COLOUR)]
    );
    chain.frame();
    assert_eq!(
        std::mem::take(&mut seen().shown),
        [first.bytes[0], second.bytes[0]]
    );
    assert!(seen().captions.is_empty());

    // Over 64: no tile; both boxes hold 64, the note explains in white, and the window shows again next frame.
    set_text(row.width, "65");
    ask(CUSTOM_SIZE, CUSTOM_SIZE);
    assert!(requests().is_empty(), "no tile of a side past 64");
    let past = size_row::refusal_note(Refusal::Past(Past::Most), LIMITS);
    assert_eq!(
        past.to_str(),
        Ok("A side is 64 at most;\nthe box now holds 64")
    );
    assert_eq!(
        std::mem::take(&mut seen().captions),
        [
            (row.height, "65".to_owned()),
            (row.width, "64".to_owned()),
            (row.height, "64".to_owned()),
            (row.note, past.to_str().expect("ASCII").to_owned())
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
    chain.frame();
    assert_eq!(
        std::mem::take(&mut seen().shown),
        [first.bytes[0], second.bytes[0]],
        "the window and the widget its click hides with it"
    );
    assert!(seen().captions.is_empty());
    chain.frame();
    assert!(seen().shown.is_empty(), "once");

    // Under 1, typed in the height: clamped to the lower limit.
    set_text(row.height, "0");
    ask(CUSTOM_SIZE, CUSTOM_SIZE);
    assert!(requests().is_empty());
    assert_eq!(
        std::mem::take(&mut seen().captions),
        [
            (row.width, "0".to_owned()),
            (row.width, "1".to_owned()),
            (row.height, "1".to_owned()),
            (
                row.note,
                "A side is 1 at least;\nthe box now holds 1".to_owned()
            )
        ]
    );
    seen().colours.clear();

    // A GUI holding another window: the boxes are left alone and forgotten, with their last seen values.
    set_text(row.width, "5");
    chain.frame();
    assert_eq!(
        std::mem::take(&mut seen().captions),
        [(row.height, "5".to_owned())]
    );
    set_text(row.width, "6");
    chain.keep(0x5170);
    chain.frame();
    assert!(seen().captions.is_empty(), "nothing written");
    assert!(KEPT.boxes().is_none());

    // No row in any window: the default square.
    ask(CUSTOM_SIZE, CUSTOM_SIZE);
    assert_eq!(*requests(), [(EDITOR, [16, 16, 0])]);
    requests().clear();

    // A side typed in a new window's height before its first frame is used: the boxes are read as made.
    let _ = make_window(&mut window(1, 0, 8));
    let fresh = KEPT.boxes().expect("the fresh window's boxes");
    set_text(fresh.height, "7");
    ask(CUSTOM_SIZE, CUSTOM_SIZE);
    assert_eq!(*requests(), [(EDITOR, [7, 7, 0])]);

    // A TileEditor without a GUI, and a state without a TileEditor, hold no window either.
    for cut in [Chain::cut_gui, Chain::cut_editor] {
        let _ = make_window(&mut window(1, 0, 8));
        let newer = KEPT.boxes().expect("the newer window's boxes");
        let mut chain = Chain::keeping(newer.window);
        chain.frame();
        assert!(KEPT.boxes().is_some());
        cut(&mut chain);
        chain.frame();
        assert!(KEPT.boxes().is_none());
    }
}

#[test]
fn the_log_names_the_tile_or_the_refusal() {
    let side = |cells, read| crate::hooks::maps::size_row::Side { cells, read };
    let typed = Sides {
        width: side(64, crate::hooks::maps::size_row::Read::Number),
        height: side(3, crate::hooks::maps::size_row::Read::Number),
    };
    assert_eq!(
        line(Sides::both(typed.width)),
        "tile builder: a new 64 x 64 tile from the New Tile window"
    );
    assert_eq!(
        line(typed),
        "tile builder: no tile from the New Tile window, its sides 64 x 3 differ and only a square is made"
    );
    let refused = Sides {
        width: side(64, crate::hooks::maps::size_row::Read::Clamped(Past::Most)),
        ..typed
    };
    assert_eq!(
        line(refused),
        "tile builder: no tile from the New Tile window, a side was past 1..64; the boxes now hold 64 x 3; the width \
         was past 1..64, so 64"
    );
    assert_eq!(label(16).to_str(), Ok("16 x 16"));
}
