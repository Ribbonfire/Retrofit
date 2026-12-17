use std::cell::{Cell, RefCell};
use std::fs;
use std::ptr;
use std::time::{Duration, SystemTime};

use retrofit_testfolder::TestFolder;

use super::*;
use crate::game::build::editor_play::data;
use crate::hooks::maps::editor_play::test_editor::{FakeEditor, memory};

const PATH: &str = "$CONTENT_retrofit-test/hills.world";

thread_local! {
    /// What the click called, in order.
    static CALLED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// The item the fake lookup gives, with a reference of its own.
    static ITEM: Cell<*const u8> = const { Cell::new(ptr::null()) };
    static CONTROL: Cell<*mut ControlBlock> = const { Cell::new(ptr::null_mut()) };
    /// The world's file, which the save writes while there is one.
    static FILE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

fn called(call: impl Into<String>) {
    CALLED.with_borrow_mut(|calls| calls.push(call.into()));
}

// # Safety
// `text` is a live string.
unsafe fn text(text: *const MsvcString) -> String {
    // SAFETY: the caller's contract.
    String::from_utf8_lossy(unsafe { (*text).bytes() }).into_owned()
}

// The game's save: it writes the world when there is no copy of the last save or the copy differs from the world
// (which is a table here), and keeps a new copy whether or not the write succeeded.
unsafe extern "C-unwind" fn save(core: *mut u8) {
    called("save");
    // SAFETY: the stand-in's core, whose world has its copy at `SAVED`.
    unsafe {
        let world = open_world(core).expect("a world");
        let slot = world.add(world::SAVED).cast::<*mut u8>();
        if slot.read().is_null() {
            slot.write(
                Box::leak(Box::new([0_u64; data::SIZE / 8]))
                    .as_mut_ptr()
                    .cast(),
            );
        } else if slot.read().read() != data::EMPTY {
            return;
        }
        slot.read().write(TABLE);
    }
    FILE.with_borrow(|file| {
        if let Some(file) = file {
            // A second after the previous write: two saves in one test can land in the same clock tick.
            let last = fs::metadata(file)
                .and_then(|meta| meta.modified())
                .expect("its time");
            fs::write(file, b"{}").expect("the save");
            stamp(file, last + Duration::from_secs(1));
        }
    });
}

const TABLE: u8 = 1;

unsafe extern "C-unwind" fn free(_: *mut save::Value) {}

unsafe extern "C-unwind" fn last_open_set(_: *mut u8, path: *const MsvcString) {
    // SAFETY: the world's path, as the click passes it.
    called(format!("opens {} again", unsafe { text(path) }));
}

unsafe extern "C-unwind" fn by_path(
    _: *mut u8,
    out: *mut SharedItem,
    path: *const MsvcString,
) -> *mut SharedItem {
    // SAFETY: as above; the out place is the click's own.
    unsafe {
        called(format!("looks up {}", text(path)));
        (*out).item = ITEM.get();
        (*out).control = CONTROL.get();
    }
    out
}

unsafe extern "C-unwind" fn id_of(_: *const u8, out: *mut ContentId) -> *mut ContentId {
    // SAFETY: the click's own out parameter.
    unsafe { out.write(ContentId([7; 24])) };
    out
}

unsafe extern "C-unwind" fn fill(
    _: *const MsvcString,
    _: u32,
    _: *const MsvcString,
    _: *const ContentId,
    _: *const ContentId,
    _: *const Mods,
    _: *mut u8,
) -> u8 {
    unreachable!("the click fills no start")
}

unsafe extern "C-unwind" fn destroy(_: *mut ControlBlock) {
    called("item destroyed");
}

unsafe extern "C-unwind" fn delete(_: *mut ControlBlock) {
    called("count deleted");
}

static COUNT_VTABLE: [unsafe extern "C-unwind" fn(*mut ControlBlock); 2] = [destroy, delete];

/// Makes the lookup return an item of `kind` whose file is `file`, held by `uses` references, one of them the click's.
fn item_of(kind: u32, file: &'static std::ffi::CStr, uses: i32) -> &'static ControlBlock {
    let found = memory::<0x80>();
    // SAFETY: the item's fields, inside the memory just made.
    unsafe {
        found.add(item::KIND).cast::<u32>().write(kind);
        found
            .add(item::WORLD_FILE)
            .cast::<MsvcString>()
            .write(MsvcString::over(file));
    }
    let control = Box::into_raw(Box::new(ControlBlock {
        vtable: &COUNT_VTABLE,
        uses: AtomicI32::new(uses),
        weaks: AtomicI32::new(1),
    }));
    ITEM.set(found);
    CONTROL.set(control);
    // SAFETY: just allocated and never freed.
    unsafe { &*control }
}

/// A player's world in the test's folder, already saved by the game and unchanged since.
struct World {
    users: TestFolder,
    file: PathBuf,
    editor: FakeEditor,
}

fn stamp(file: &Path, at: SystemTime) {
    fs::File::options()
        .write(true)
        .open(file)
        .and_then(|file| file.set_modified(at))
        .expect("stamped");
}

fn world(test: &str) -> World {
    let users = TestFolder::new(test);
    let folder = users.join("User_1").join("Worlds").join("retrofit-test");
    fs::create_dir_all(&folder).expect("a world's folder");
    let file = folder.join("hills.world");
    fs::write(&file, b"old").expect("the world");
    stamp(&file, SystemTime::now() - Duration::from_secs(3600));
    FILE.set(Some(file.clone()));
    let editor = FakeEditor::with(c"$CONTENT_retrofit-test/hills.world");
    let copy = memory::<4>();
    // SAFETY: the copy just made and the stand-in's world, each with room for what is written.
    unsafe {
        copy.write(TABLE);
        editor.world.add(world::SAVED).cast::<*mut u8>().write(copy);
    }
    World {
        users,
        file,
        editor,
    }
}

impl World {
    fn calls(&self) -> Calls {
        Calls {
            users: Some(self.users.to_path_buf()),
            ..calls(&self.editor)
        }
    }
}

fn calls(editor: &FakeEditor) -> Calls {
    Calls {
        save,
        free,
        last_open_set,
        by_path,
        id_of,
        fill,
        editor: editor.cell as usize,
        content_manager: Box::leak(Box::new(memory::<1>())) as *mut *mut u8 as usize,
        users: None,
    }
}

/// What the click resulted in, and what it called.
fn click(calls: &Calls) -> (Result<Pending, Refusal>, Vec<String>) {
    // SAFETY: the stand-in editor and its calls, never freed.
    let pending = unsafe { calls.prepare() };
    (pending, CALLED.take())
}

fn refused(calls: &Calls) -> (Option<Refusal>, Vec<String>) {
    let (pending, called) = click(calls);
    (pending.err(), called)
}

#[test]
fn a_click_saves_the_world_and_keeps_its_item_the_spot_and_the_way_back() {
    let world = world("play-click");
    let editor = &world.editor;
    editor.put(EYE, [10.0f32, 20.0, 300.0]);
    editor.put(TARGET, [10.0f32, 50.0]);
    editor.put(BOUNDS, [-8i32, 8, -8, 8]);
    let count = item_of(item::WORLD, c"$CONTENT_abc/hills.world", 2);
    let (pending, called) = click(&world.calls());
    let Ok(pending) = pending else {
        unreachable!("a world to start");
    };
    assert_eq!(
        called,
        [
            "save".to_owned(),
            format!("looks up {PATH}"),
            format!("opens {PATH} again")
        ]
    );
    assert_eq!(pending.file, "$CONTENT_abc/hills.world");
    assert_eq!(pending.id, ContentId([7; 24]));
    assert_eq!((pending.spot.x, pending.spot.y), (10.0, 20.0));
    let back = pending.back.world().expect("a world's way back");
    assert_eq!((back.path.as_str(), back.bounds), (PATH, [-8, 8, -8, 8]));
    assert_eq!(count.uses.load(Ordering::SeqCst), 1, "the game's own left");
    assert_eq!(
        fs::read(&world.file).expect("the world"),
        b"{}",
        "written again"
    );
}

// The game's own Save failed but counts as done, so the next Save finds nothing to write.
#[test]
fn a_world_the_game_takes_as_saved_is_written_all_the_same_and_not_played_when_that_fails() {
    let world = world("play-unwritten");
    let calls = world.calls();
    item_of(item::WORLD, c"$CONTENT_abc/hills.world", 2);
    FILE.set(None);
    assert_eq!(
        refused(&calls),
        (
            Some(Refusal::NotWritten(world.file.clone())),
            vec!["save".to_owned()]
        )
    );
    assert_eq!(
        refused(&calls).0,
        Some(Refusal::NotWritten(world.file.clone()))
    );
    // SAFETY: the stand-in's world, alive in this test.
    let copy = unsafe {
        world
            .editor
            .world
            .add(world::SAVED)
            .cast::<*mut u8>()
            .read()
    };
    assert!(copy.is_null(), "so the editor's own Save writes it too");
    FILE.set(Some(world.file.clone()));
    assert!(click(&calls).0.is_ok(), "the file can be written again");
}

#[test]
fn a_world_in_no_players_folder_is_neither_saved_nor_played() {
    let world = world("play-elsewhere");
    let elsewhere = (Some(Refusal::NotInWorlds(PATH.to_owned())), Vec::new());
    assert_eq!(
        refused(&calls(&world.editor)),
        elsewhere,
        "no players' folder"
    );
    let folder = world.file.parent().expect("its folder");
    fs::remove_dir_all(folder).expect("removed");
    assert_eq!(refused(&world.calls()), elsewhere, "no such world there");
}

#[test]
fn every_refusal_says_its_words_but_the_one_the_games_save_as_answers() {
    let refusals = [
        (Refusal::Off, Some(refused::SEE_LOG)),
        (Refusal::NoEditor, Some(refused::SEE_LOG)),
        (Refusal::NeverSaved, None),
        (Refusal::NotInWorlds(PATH.to_owned()), Some(NOT_IN_WORLDS)),
        (
            Refusal::NotWritten(PathBuf::from("C:/x.world")),
            Some(NOT_WRITTEN),
        ),
        (Refusal::NoContentManager, Some(refused::SEE_LOG)),
        (Refusal::NoItem(PATH.to_owned()), Some(NOT_IN_WORLDS)),
        (Refusal::NotAWorld(PATH.to_owned(), 3), Some(NOT_IN_WORLDS)),
        (Refusal::OddFile(PATH.to_owned()), Some(refused::SEE_LOG)),
    ];
    for (refusal, words) in refusals {
        assert_eq!(refusal.words(), words, "{refusal:?}");
        assert!(words.is_none_or(refused::fits), "{refusal:?}");
        assert!(
            refusal.to_string().starts_with("editor play: "),
            "{refusal}"
        );
    }
}

#[test]
fn the_last_reference_to_the_item_goes_as_the_games_own_would() {
    let world = world("play-item");
    item_of(item::WORLD, c"$CONTENT_abc/hills.world", 1);
    let (pending, called) = click(&world.calls());
    assert!(pending.is_ok());
    assert_eq!(called[2..4], ["item destroyed", "count deleted"]);
}

#[test]
fn a_click_with_no_editor_or_no_world_saves_nothing() {
    let editor = FakeEditor::with(c"$CONTENT_retrofit-test/hills.world");
    let calls = calls(&editor);
    let nothing = (Some(Refusal::NoEditor), Vec::new());
    // SAFETY: the stand-in core's and exe's own pointers.
    unsafe {
        let holder = editor.core.add(editor_core::WORLD).cast::<*mut u8>();
        holder.write(ptr::null_mut());
        assert_eq!(refused(&calls), nothing);
        editor.put(instance::CORE, ptr::null_mut::<u8>());
        assert_eq!(refused(&calls), nothing);
        *editor.cell = ptr::null_mut();
        assert_eq!(refused(&calls), nothing);
    }
}

#[test]
fn a_world_never_saved_or_not_one_a_game_opens_starts_nothing() {
    let never = FakeEditor::with(c"");
    assert_eq!(
        refused(&calls(&never)),
        (Some(Refusal::NeverSaved), vec!["save".to_owned()])
    );

    let world = world("play-odd");
    let calls = world.calls();
    let why = || refused(&calls).0;
    ITEM.set(ptr::null());
    CONTROL.set(ptr::null_mut());
    assert_eq!(why(), Some(Refusal::NoItem(PATH.to_owned())));
    let count = item_of(3, c"$CONTENT_abc/hills.tile", 2);
    assert_eq!(why(), Some(Refusal::NotAWorld(PATH.to_owned(), 3)));
    assert_eq!(count.uses.load(Ordering::SeqCst), 1, "given back");
    item_of(item::WORLD, c"C:/hills.world", 2);
    let (odd, called) = refused(&calls);
    assert_eq!(odd, Some(Refusal::OddFile("C:/hills.world".to_owned())));
    assert!(!called.iter().any(|call| call.starts_with("opens")));
    // SAFETY: the stand-in exe's own pointer.
    unsafe { *(calls.content_manager as *mut *mut u8) = ptr::null_mut() };
    assert_eq!(why(), Some(Refusal::NoContentManager));
}
