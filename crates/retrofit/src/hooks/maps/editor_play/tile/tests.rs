use std::ffi::c_void;
use std::fs::{self, File};
use std::mem;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use retrofit_testfolder::TestFolder;

use super::{
    ContentId, NOT_IN_TILES, NOT_WRITTEN, PENDING, Pending, Refusal, SETUP, STATE, Setup, Spot,
    TileBack, checked, editor, frame, refused,
};
use crate::game::build::{tile, tile_editor, tile_editor_state};
use crate::hooks::maps::editor_play::test_editor::memory;
use crate::hooks::msvc::{EmptyFunction, MsvcString, PlainFunction};

/// Serializes the tests that use the frame's state and the clicks.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

#[test]
fn every_refusal_says_tile_play_and_that_nothing_starts_or_what_comes_next() {
    let refusals = [
        (Refusal::Off, Some(refused::SEE_LOG)),
        (Refusal::NoTile, Some(refused::SEE_LOG)),
        (Refusal::OtherTile, Some(refused::SEE_LOG)),
        (Refusal::NeverSaved, None),
        (
            Refusal::NotInTiles("$GAME_DATA/Terrain".to_owned()),
            Some(NOT_IN_TILES),
        ),
        (
            Refusal::NotWritten(PathBuf::from("C:/x.tile")),
            Some(NOT_WRITTEN),
        ),
        (Refusal::OddSize([0, 65]), Some(refused::SEE_LOG)),
        (Refusal::NoFolder, Some(refused::SEE_LOG)),
        (Refusal::World("denied".to_owned()), Some(refused::SEE_LOG)),
        (Refusal::NoContent, Some(refused::SEE_LOG)),
        (
            Refusal::NoItem("$CONTENT_a/b.tile".to_owned()),
            Some(NOT_IN_TILES),
        ),
    ];
    for (refusal, words) in refusals {
        assert_eq!(refusal.words(), words, "{refusal:?}");
        assert!(words.is_none_or(refused::fits), "{refusal:?}");
        let line = refusal.to_string();
        assert!(line.starts_with("tile play: "), "{line}");
        assert!(
            line.ends_with("Play starts nothing")
                || line.ends_with("then Play starts it")
                || line.ends_with("Play starts only a tile saved there"),
            "{line}"
        );
    }
    assert_eq!(
        Refusal::OddSize([0, 65]).to_string(),
        "tile play: the tile is 0 x 65 cells, past 1 to 64; Play starts nothing"
    );
}

#[test]
fn the_frame_keeps_the_open_editor_and_drops_a_click_it_cannot_start() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let mut state = vec![0u8; 0x300];
    let state = state.as_mut_ptr();
    let pending = || {
        *PENDING.lock().expect("unpoisoned") = Some(Pending {
            tile: "$CONTENT_a/b.tile".to_owned(),
            id: ContentId::default(),
            spot: Spot {
                x: 0.0,
                y: 0.0,
                yaw: 0.0,
            },
            back: TileBack {
                tile: "$CONTENT_a/b.tile".to_owned(),
                camera: [0.0; 14],
            },
        });
    };
    let never = || -> u32 { unreachable!("asked again with no game started") };
    // SAFETY: a stand-in state for the frame to store. A pending click goes to the start, which is not installed here
    // and refuses it before reading the state.
    unsafe {
        // The editor stays and nothing was clicked: it is the editor a click reaches.
        assert_eq!(frame(state, 0, never), 0);
        assert_eq!(STATE.load(Ordering::SeqCst), state as usize);
        // A click the start refuses is consumed, and the editor stays.
        pending();
        let ((), lines) = crate::log::capture::lines(|| assert_eq!(frame(state, 0, never), 0));
        assert!(PENDING.lock().expect("unpoisoned").is_none());
        assert_eq!(
            lines,
            [
                "tile play: the game refused to start $CONTENT_a/b.tile; the game's own message says why"
            ]
        );
        // The editor is closing: its state and any click not yet started are dropped.
        pending();
        assert_eq!(frame(state, 3, never), 3);
    }
    assert!(PENDING.lock().expect("unpoisoned").is_none());
    assert_eq!(STATE.load(Ordering::SeqCst), 0);
    assert_eq!(editor(), None);
}

const ID: &str = "c7da8a36-d748-4532-86bb-8766f2bfcb2b";

/// The copy of the save's `then` the stand-in save keeps, as 1.1 keeps it in its request.
static KEPT: AtomicUsize = AtomicUsize::new(0);

// 1.1's save of a tile: it copies `then` with `_Copy` (slot 0) into its request, marks a save as pending and returns;
// the editor's update writes the files a frame or more later and calls the copy.
unsafe extern "C-unwind" fn save_later(
    editor: *mut u8,
    _unread: usize,
    then: *const PlainFunction,
) {
    // SAFETY: a live std::function<void()> as MSVC lays it out, its impl pointer after the 7 qwords of storage; the
    // stand-in editor's byte.
    unsafe {
        editor.add(tile_editor::SAVE_KEPT).write(1);
        let implementation = then.cast::<usize>().add(7).read() as *const *const usize;
        let copy: unsafe extern "C" fn(*const c_void, *mut c_void) -> *mut c_void =
            mem::transmute(implementation.read().read());
        let request = memory::<8>();
        KEPT.store(
            copy(implementation.cast(), request.cast()) as usize,
            Ordering::SeqCst,
        );
    }
}

// The editor's update takes the pending save and clears its byte. Returns `None` when there is no kept copy.
fn take_kept() -> Option<*mut c_void> {
    let editor = editor().expect("an open editor");
    // SAFETY: the stand-in editor's byte.
    unsafe { editor.add(tile_editor::SAVE_KEPT).write(0) };
    let copy = KEPT.swap(0, Ordering::SeqCst) as *mut c_void;
    (!copy.is_null()).then_some(copy)
}

// The editor's update after the write succeeded: calls the kept copy's `_Do_call` (slot 2).
fn run_kept_then() {
    let copy = take_kept().expect("the save kept a then");
    // SAFETY: the copy `save_later` made, a live Plain.
    unsafe {
        let call: unsafe extern "C" fn(*mut c_void) =
            mem::transmute(copy.cast::<*const usize>().read().add(2).read());
        call(copy);
    }
}

unsafe extern "C-unwind" fn no_check(_editor: *mut u8, _then: *const PlainFunction) {}
unsafe extern "C-unwind" fn no_save_as(_gui: *mut u8, _then: *const EmptyFunction) {}

// The open Tile Builder with the tile `road.tile` of the content folder `ID`, 4 x 4 cells, through its state.
fn open_tile() -> *mut u8 {
    let (state, editor, open) = (memory::<0x60>(), memory::<0x70>(), memory::<0x10>());
    // SAFETY: each field lies in the memory just made, which is usize-aligned as the fields are.
    unsafe {
        open.add(tile::FOLDER)
            .cast::<MsvcString>()
            .write(MsvcString::over(
                c"$CONTENT_c7da8a36-d748-4532-86bb-8766f2bfcb2b",
            ));
        open.add(tile::NAME)
            .cast::<MsvcString>()
            .write(MsvcString::over(c"road.tile"));
        open.add(tile::CELLS).cast::<[i32; 2]>().write([4, 4]);
        editor.add(tile_editor::TILE).cast::<*mut u8>().write(open);
        editor
            .add(tile_editor::WRITES)
            .cast::<u16>()
            .write_unaligned(1);
        state
            .add(tile_editor_state::EDITOR)
            .cast::<*mut u8>()
            .write(editor);
    }
    state
}

// 1.1 writes the tile after the click's save returns (the game's log showed the file 61 ms after Play's check). Play
// waits for the save's `then` and only then reads the file. A single test, because the setup is set once per run and
// names one folder.
#[test]
fn play_reads_the_tile_when_the_save_runs_its_then_and_says_a_save_that_never_does() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let users = TestFolder::new("tile-play-saved");
    let folder = users.join("User_1").join("Tiles").join(ID);
    fs::create_dir_all(&folder).expect("the tile's folder");
    let file = folder.join("road.tile");
    let write = |at: SystemTime| {
        fs::write(&file, b"tile").expect("the tile");
        File::options()
            .write(true)
            .open(&file)
            .and_then(|f| f.set_modified(at))
            .expect("its time");
    };
    let an_hour_ago = SystemTime::now() - Duration::from_secs(3600);
    SETUP.get_or_init(|| Setup {
        check: no_check,
        save: save_later,
        save_as: no_save_as,
        world: users.join("tile_play.world"),
        users: Some(users.to_path_buf()),
        kept: true,
    });
    STATE.store(open_tile() as usize, Ordering::SeqCst);
    for (written, line) in [
        (false, format!("tile play: the save did not write {} (the game's log says why); Play starts nothing", file.display())),
        (true, "tile play: the game has not taken Retrofit's folder, where the tile's world goes; Play starts nothing".to_owned()),
    ] {
        write(an_hour_ago);
        let ((), clicked) = crate::log::capture::lines(checked);
        assert_eq!(clicked, Vec::<String>::new(), "the click waits for the save");
        if written {
            write(SystemTime::now());
        }
        let ((), lines) = crate::log::capture::lines(run_kept_then);
        assert_eq!(lines, [line]);
    }

    // 1.1 runs the save's `then` only after a successful write (build 915 at 0xf2a78e): a save the editor's update
    // took without running it is reported once, on the next frame. So is a tile opened meanwhile, or a closed editor.
    let state = STATE.load(Ordering::SeqCst) as *mut u8;
    let never = || -> u32 { unreachable!("asked again with no game started") };
    let frame_lines = |next| {
        // SAFETY: the stand-in state, with nothing pending to start.
        crate::log::capture::lines(|| assert_eq!(unsafe { frame(state, next, never) }, next)).1
    };

    write(an_hour_ago);
    let ((), clicked) = crate::log::capture::lines(checked);
    assert_eq!(clicked, Vec::<String>::new());
    assert_eq!(frame_lines(0), Vec::<String>::new(), "the save still waits");
    assert!(
        take_kept().is_some(),
        "the update took it, and the write did not take"
    );
    assert_eq!(
        frame_lines(0),
        [format!(
            "tile play: the save did not write {} (the game's log says why); Play starts nothing",
            file.display()
        )]
    );
    assert_eq!(frame_lines(0), Vec::<String>::new(), "said once");

    crate::log::capture::lines(checked);
    assert_eq!(
        frame_lines(3),
        ["tile play: the Tile Builder closed before the save was done; Play starts nothing"]
    );
    KEPT.store(0, Ordering::SeqCst);

    STATE.store(state as usize, Ordering::SeqCst);
    crate::log::capture::lines(checked);
    let open = editor().expect("an open editor");
    // SAFETY: the stand-in editor's tile, as `open_tile` laid it out.
    unsafe {
        let tile = open.add(tile_editor::TILE).cast::<*mut u8>().read();
        tile.add(tile::NAME)
            .cast::<MsvcString>()
            .write(MsvcString::over(c"other.tile"));
    }
    let ((), lines) = crate::log::capture::lines(run_kept_then);
    assert_eq!(
        lines,
        ["tile play: another tile was opened before the save was done; Play starts nothing"]
    );
    STATE.store(0, Ordering::SeqCst);
}
