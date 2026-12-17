//! Play from the Tile Builder (`game::build::TilePlaySites`).
//!
//! Play follows the clutter tool on the Tile Builder's toolbar. Its click runs the check that File > Save runs (where
//! the game asks about unsaved assets) and, once that passes, saves the tile as Save does. A tile that was never saved
//! gets the game's own Save As and no game; Play is pressed again once it is saved. Play continues when the save runs
//! its `then`. 1.1 does that a frame or more after the click, once the tile's voxel terrain is baked and the files are
//! written ("Baking Voxel Terrain"), and only if the write succeeded; a save the editor's update kept without running
//! `then` is reported on the next frame (`unwritten`). 1.0 ran `then` before the save returned, written or not, so the
//! tile's file is also checked on disk.
//!
//! The tile is then placed in a helper world in Retrofit's folder (`world`), never in the tile's own folder (a
//! Workshop upload would carry it along) nor among the player's worlds. The Tile Builder's next frame starts a
//! Creative game of that world with no save file, as the World Builder's Play does, and the game's Exit returns to the
//! Tile Builder (`states`), which reopens its last tile, the one just saved, by itself. The player starts under the
//! Tile Builder's camera, and the camera goes back where it was afterwards, as in the World Builder (`camera`).

mod camera;
mod world;

use std::ffi::{CStr, CString};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use super::back::{Back, TileBack};
use super::spawn::Spot;
use super::start::{self, ContentId, GameFrom, NoContent};
use super::{guarded, icon, off, on_disk, refused, states};
use crate::game::build::editor_play::state;
use crate::game::build::{TilePlaySites, tile, tile_editor, tile_editor_state};
use crate::hooks::InstallError;
use crate::hooks::content_folder::RETROFIT_VARIABLE;
use crate::hooks::maps::tile_builder::MOST_TILE_CELLS as MOST_CELLS;
use crate::hooks::msvc::{EmptyFunction, MsvcString, PlainFunction};
use crate::log;
use retrofit_update::layout;

/// `void CheckBeforeSave(TileEditor*, const std::function<void()>* then)`.
type CheckFn = unsafe extern "C-unwind" fn(editor: *mut u8, then: *const PlainFunction);
/// `void Save(TileEditor*, _, const std::function<void()>* then)`: rdx is unused. `then` is copied and run once the
/// save is done: inside the save, written or not (1.0, and 1.1 for a tile with the default name), or from the editor's
/// update once the write succeeded (1.1, build 915 at 0xf2a7b2; `tile_editor::SAVE_KEPT`).
type SaveFn =
    unsafe extern "C-unwind" fn(editor: *mut u8, unread: usize, then: *const PlainFunction);
/// `void ShowSaveAs(Gui*, const std::function<void()>* then)`: `then` is copied for the window's own save.
type SaveAsFn = unsafe extern "C-unwind" fn(gui: *mut u8, then: *const EmptyFunction);

struct Setup {
    check: CheckFn,
    save: SaveFn,
    save_as: SaveAsFn,
    /// The helper world's file, in Retrofit's folder.
    world: PathBuf,
    /// The game's folder for players' own content (`on_disk::users_folder`).
    users: Option<PathBuf>,
    /// Whether discovery pinned `tile_editor::SAVE_KEPT` (`TilePlaySites::save_kept`).
    kept: bool,
}

static SETUP: OnceLock<Setup> = OnceLock::new();
/// The TileEditorState while its editor is open, otherwise 0; the click reaches the editor through it.
static STATE: AtomicUsize = AtomicUsize::new(0);
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
/// A click whose save has not run its `then` yet.
static SAVING: Mutex<Option<Saving>> = Mutex::new(None);

/// Stores the game's check, save and Save As, and the folder (`DLLModules\Retrofit`) the helper world goes into.
///
/// # Safety
/// `address` gives the addresses in the loaded exe in which discovery found `sites`, and the functions there have
/// these signatures.
pub unsafe fn set(
    sites: &TilePlaySites,
    address: impl Fn(u32) -> Result<usize, InstallError>,
    folder: &Path,
) -> Result<(), InstallError> {
    // SAFETY: the caller's contract.
    let setup = unsafe {
        Setup {
            check: std::mem::transmute::<usize, CheckFn>(address(sites.save_check.rva)?),
            save: std::mem::transmute::<usize, SaveFn>(address(sites.save.rva)?),
            save_as: std::mem::transmute::<usize, SaveAsFn>(address(sites.save_as.rva)?),
            world: folder.join(layout::TILE_PLAY_WORLD_FILE),
            users: on_disk::users_folder(),
            kept: sites.save_kept.is_some(),
        }
    };
    SETUP.set(setup).map_err(|_| InstallError::AlreadyInstalled)
}

/// A tile being saved for Play: what the save's `then` checks and starts.
struct Saving {
    /// The TileEditor saving it.
    editor: *mut u8,
    folder: String,
    name: String,
    cells: [i32; 2],
    /// The tile's files as they were before the save.
    before: on_disk::Before,
}

// SAFETY: the editor pointer is only compared and read on the loop's thread, where the click and the save's `then` run.
unsafe impl Send for Saving {}

/// A saved tile, ready to start.
struct Pending {
    /// The tile's path, in the game's form.
    tile: String,
    id: ContentId,
    spot: Spot,
    back: TileBack,
}

/// Why a click starts nothing; written to the log and, more briefly, shown in the game.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Off,
    NoTile,
    /// Another tile was opened before the save was done.
    OtherTile,
    /// The save opened the game's Save As.
    NeverSaved,
    /// The tile's folder is not among the player's Tiles.
    NotInTiles(String),
    /// The save left the file (by path) unchanged.
    NotWritten(PathBuf),
    OddSize([i32; 2]),
    /// The game has not registered Retrofit's folder, where the helper world goes.
    NoFolder,
    /// The helper world could not be written, and why.
    World(String),
    NoContent,
    NoItem(String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Off => f.write_str("tile play: off for this run; Play starts nothing"),
            Self::NoTile => f.write_str("tile play: no tile open; Play starts nothing"),
            Self::OtherTile => f.write_str(
                "tile play: another tile was opened before the save was done; Play starts nothing",
            ),
            Self::NeverSaved => f.write_str(
                "tile play: the tile was never saved; the game asks where, then Play starts it",
            ),
            Self::NotInTiles(folder) => write!(
                f,
                "tile play: the tile's folder {folder} is none of your Tiles; Play starts only a tile saved there"
            ),
            Self::NotWritten(path) => write!(
                f,
                "tile play: the save did not write {} (the game's log says why); Play starts nothing",
                path.display()
            ),
            Self::OddSize([width, height]) => write!(
                f,
                "tile play: the tile is {width} x {height} cells, past 1 to {MOST_CELLS}; Play starts nothing"
            ),
            Self::NoFolder => f.write_str(
                "tile play: the game has not taken Retrofit's folder, where the tile's world goes; Play starts nothing",
            ),
            Self::World(why) => write!(
                f,
                "tile play: the tile's world could not be written, {why}; Play starts nothing"
            ),
            Self::NoContent => {
                f.write_str("tile play: the game's content is not loaded; Play starts nothing")
            }
            Self::NoItem(path) => write!(
                f,
                "tile play: {path} is no tile of the game's content; Play starts nothing"
            ),
        }
    }
}

const NOT_WRITTEN: &CStr = c"The game could not write this tile's file. Check that the disk has room and the file is not read-only or in use, then press Play again.";
const NOT_IN_TILES: &CStr = c"Play starts only tiles saved among your own. Save this one there first (File, Save As), then press Play again.";

impl Refusal {
    /// The text for the game's popup; `None` when the game shows a dialog of its own.
    fn words(&self) -> Option<&'static CStr> {
        match self {
            Self::NeverSaved => None,
            Self::NotInTiles(_) | Self::NoItem(_) => Some(NOT_IN_TILES),
            Self::NotWritten(_) => Some(NOT_WRITTEN),
            Self::Off
            | Self::NoTile
            | Self::OtherTile
            | Self::OddSize(_)
            | Self::NoFolder
            | Self::World(_)
            | Self::NoContent => Some(refused::SEE_LOG),
        }
    }

    // Called on the loop's thread, where the click, the save's `then` and the frame run.
    fn say(&self) {
        log::line(&self.to_string());
        if let Some(words) = self.words() {
            // SAFETY: every caller runs on the loop's thread, which is the main thread.
            unsafe { refused::tell(words) };
        }
    }
}

/// The button's click. Runs File > Save's check, which calls `checked` at once or after the player answers its dialog;
/// `checked` runs the save, whose `then` is `saved`. The game's functions run between ours in each step and may
/// throw, so none of them is guarded.
pub fn request() {
    if let Err(refusal) = check() {
        refusal.say();
    }
}

fn setup() -> Result<&'static Setup, Refusal> {
    SETUP.get().filter(|_| !off()).ok_or(Refusal::Off)
}

fn check() -> Result<(), Refusal> {
    let setup = setup()?;
    let editor = editor().ok_or(Refusal::NoTile)?;
    PlainFunction::with(checked, |then| {
        // SAFETY: the check called as File > Save calls it, on the editor's GUI update; it copies `then` if it keeps
        // it.
        unsafe { (setup.check)(editor, then) }
    });
    Ok(())
}

// The check passed: saves the tile with `saved` as its `then`, or reports why not.
fn checked() {
    // SAFETY: the check's `then`, on the editor's GUI update, as for File > Save.
    let ready = setup().and_then(|setup| unsafe { setup.before_save() });
    let (setup, saving) = match ready {
        Ok(ready) => ready,
        Err(refusal) => return refusal.say(),
    };
    let editor = saving.editor;
    *saving_slot() = Some(saving);
    PlainFunction::with(saved, |then| {
        // SAFETY: the save called as the menu's `then` calls it, with the TileEditor; it copies `then` to run once the
        // save is done, and writes an open tile whether or not it changed (`tile_editor::WRITES`).
        unsafe { (setup.save)(editor, 0, then) }
    });
}

// The save's `then`: once the tile is written, queues it for the next frame to start, or reports why not.
fn saved() {
    let Some(saving) = saving_slot().take() else {
        return;
    };
    // SAFETY: the save's `then`, on the loop's thread with the TileEditor that saved still open, as `after_save`
    // checks.
    match setup().and_then(|setup| unsafe { setup.after_save(saving) }) {
        Ok((pending, cells)) => {
            log::line(&format!(
                "tile play: saved; {} ({} x {}) starts as a Creative game",
                pending.tile, cells[0], cells[1]
            ));
            *pending_slot() = Some(pending);
        }
        Err(refusal) => refusal.say(),
    }
}

fn saving_slot() -> std::sync::MutexGuard<'static, Option<Saving>> {
    SAVING.lock().unwrap_or_else(PoisonError::into_inner)
}

fn pending_slot() -> std::sync::MutexGuard<'static, Option<Pending>> {
    PENDING.lock().unwrap_or_else(PoisonError::into_inner)
}

fn editor() -> Option<*mut u8> {
    let state = STATE.load(Ordering::SeqCst);
    if state == 0 {
        return None;
    }
    // SAFETY: the live TileEditorState the frame stored, read on the loop's thread; the state's load stores the
    // TileEditor at this offset.
    let editor = unsafe { ((state + tile_editor_state::EDITOR) as *const *mut u8).read() };
    (!editor.is_null()).then_some(editor)
}

// One of the game's std::strings as a Rust string.
//
// # Safety
// `string` is a live std::string.
unsafe fn text(string: *const u8) -> String {
    // SAFETY: the caller's contract.
    String::from_utf8_lossy(unsafe { (*string.cast::<MsvcString>()).bytes() }).into_owned()
}

impl Setup {
    // # Safety
    // On the editor's GUI update.
    unsafe fn before_save(&self) -> Result<(&Self, Saving), Refusal> {
        let editor = editor().ok_or(Refusal::NoTile)?;
        // SAFETY: the TileEditor's fields and its tile's, read while it runs (the save's digest pins the offsets).
        let (tile, writes) = unsafe {
            (
                *editor.add(tile_editor::TILE).cast::<*const u8>(),
                editor
                    .add(tile_editor::WRITES)
                    .cast::<u16>()
                    .read_unaligned(),
            )
        };
        if tile.is_null() {
            return Err(Refusal::NoTile);
        }
        // SAFETY: as above.
        let (folder, name, cells) = unsafe {
            (
                text(tile.add(tile::FOLDER)),
                text(tile.add(tile::NAME)),
                tile.add(tile::CELLS).cast::<[i32; 2]>().read_unaligned(),
            )
        };
        if name.is_empty() {
            // SAFETY: the save as the menu runs it, or the Save As window it would open, on the editor's GUI update.
            unsafe { self.save_as_new(editor, writes) };
            return Err(Refusal::NeverSaved);
        }
        if !cells.iter().all(|side| (1..=MOST_CELLS).contains(side)) {
            return Err(Refusal::OddSize(cells));
        }
        // Checked before saving, so Play never writes a tile it would then refuse (one from a mod or the Workshop).
        let files = (self.users.as_deref())
            .map(|users| on_disk::copies(users, on_disk::Kind::Tiles, &folder, &name))
            .unwrap_or_default();
        if files.is_empty() {
            return Err(Refusal::NotInTiles(folder));
        }
        let saving = Saving {
            editor,
            folder,
            name,
            cells,
            before: on_disk::Before::of(files),
        };
        Ok((self, saving))
    }

    // # Safety
    // In the save's `then`, on the loop's thread.
    unsafe fn after_save(&self, saving: Saving) -> Result<(Pending, [i32; 2]), Refusal> {
        let Saving {
            editor: saved_by,
            folder,
            name,
            cells,
            before,
        } = saving;
        let editor = editor()
            .filter(|&open| open == saved_by)
            .ok_or(Refusal::NoTile)?;
        let path = format!("{folder}/{name}");
        // SAFETY: the live TileEditor, on the loop's thread.
        if unsafe { open_tile(editor) }.as_ref() != Some(&path) {
            return Err(Refusal::OtherTile);
        }
        if let Some(file) = before.unwritten() {
            return Err(Refusal::NotWritten(file));
        }
        if !icon::folder_taken() {
            return Err(Refusal::NoFolder);
        }
        let lookup = CString::new(path.clone()).map_err(|_| Refusal::NoItem(path.clone()))?;
        // SAFETY: on the main thread, while the game's content lives.
        let id = unsafe { start::content_id(&lookup) }.map_err(|missing| match missing {
            NoContent::Manager => Refusal::NoContent,
            NoContent::Item => Refusal::NoItem(path.clone()),
        })?;
        // Written last, so a click refused earlier leaves the previous helper world in place.
        fs::write(&self.world, world::text(&path, cells))
            .map_err(|error| Refusal::World(format!("{}: {error}", self.world.display())))?;
        // SAFETY: the live TileEditor, on its GUI update.
        let camera = unsafe { camera::read(editor) };
        let pending = Pending {
            spot: camera::spot(&camera, cells),
            back: TileBack {
                tile: path.clone(),
                camera,
            },
            tile: path,
            id,
        };
        Ok((pending, cells))
    }

    // A tile with no name. If the save would write, it opens Save As itself; otherwise Save As is opened as the menu
    // opens it.
    //
    // # Safety
    // `editor` is the live TileEditor, on its GUI update.
    unsafe fn save_as_new(&self, editor: *mut u8, writes: u16) {
        if writes != 0 {
            // A `then` that does nothing: the Save As window the save opens runs it after its own save.
            // SAFETY: the caller's contract.
            PlainFunction::with(|| {}, |then| unsafe { (self.save)(editor, 0, then) });
            return;
        }
        // SAFETY: the caller's contract; the editor's GUI, on which the save opens Save As.
        let gui = unsafe { *editor.add(tile_editor::GUI).cast::<*mut u8>() };
        if !gui.is_null() {
            // SAFETY: as above.
            unsafe { (self.save_as)(gui, &EmptyFunction::new()) };
        }
    }
}

/// Runs one Tile Builder frame, given the state's answer `next` and a way to ask the state again, and returns the
/// answer for the loop. While the editor stays (0), it is the editor a click reaches, and a click saved since the
/// last frame starts its game.
///
/// # Safety
/// `state` is the live TileEditorState the loop asked for its next state, on the loop's thread.
pub unsafe fn frame(state: *mut u8, next: u32, ask_again: impl FnOnce() -> u32) -> u32 {
    if next != 0 {
        STATE.store(0, Ordering::SeqCst);
        *pending_slot() = None;
        if saving_slot().take().is_some() {
            log::line(
                "tile play: the Tile Builder closed before the save was done; Play starts nothing",
            );
        }
        return next;
    }
    STATE.store(state as usize, Ordering::SeqCst);
    if let Some(editor) = editor() {
        // SAFETY: the caller's contract; the live TileEditor and its tile, between its updates.
        guarded((), || unsafe {
            camera::settle(editor, || open_tile(editor))
        });
        // SAFETY: as above.
        unsafe { unwritten(editor) };
    }
    // SAFETY: the caller's contract.
    let Some((spot, back)) = (unsafe { begin(state) }) else {
        return next;
    };
    let again = states::start_game(state::TILE_EDITOR, spot, Back::Tile(back), ask_again);
    if again == state::GAME {
        STATE.store(0, Ordering::SeqCst);
    } else {
        log::line(&format!(
            "tile play: the Tile Builder answered {again}, not the game; Play starts nothing"
        ));
    }
    again
}

// Reports, once, a click whose save the editor's update kept without running its `then`, which 1.1 does when the
// write failed.
//
// # Safety
// `editor` is the live TileEditor, between its updates on the loop's thread.
unsafe fn unwritten(editor: *mut u8) {
    if !SETUP.get().is_some_and(|setup| setup.kept) {
        return;
    }
    let mut slot = saving_slot();
    if !slot.as_ref().is_some_and(|saving| saving.editor == editor) {
        return;
    }
    // SAFETY: the caller's contract; the kept save's digest pins the byte (`tile_editor::SAVE_KEPT`).
    if unsafe { editor.add(tile_editor::SAVE_KEPT).read() } != 0 {
        return;
    }
    let taken = slot.take();
    drop(slot);
    match taken.and_then(|saving| saving.before.unwritten()) {
        Some(file) => Refusal::NotWritten(file).say(),
        None => log::line(
            "tile play: the save ended and the game ran nothing after it; Play starts nothing",
        ),
    }
}

// Fills the start info for a saved tile and asks the state for the game. Returns the player's spot and the way back,
// or `None` when no saved tile is waiting or the game refused.
//
// # Safety
// As for `frame`.
unsafe fn begin(tile_editor_state: *mut u8) -> Option<(Spot, TileBack)> {
    let pending = pending_slot().take()?;
    if off() {
        log::line(&Refusal::Off.to_string());
        return None;
    }
    let world = format!(
        "{}/{}",
        RETROFIT_VARIABLE.to_string_lossy(),
        layout::TILE_PLAY_WORLD_FILE
    );
    // SAFETY: the caller's contract; the state shares the start info as every GameState does, and the next-state
    // field is where the state's slot reads it (the slot's digest pins the offset).
    unsafe { FROM_TILE_BUILDER.ask(tile_editor_state, &world, &pending.tile, &pending.id) }
        .then_some((pending.spot, pending.back))
}

const FROM_TILE_BUILDER: GameFrom = GameFrom {
    feature: "tile play",
    state: "the Tile Builder's state",
    next: tile_editor_state::NEXT,
};

// The path of the tile open in the TileEditor `editor`, in the game's form; `None` if no tile is open or it was never
// saved.
//
// # Safety
// `editor` is the live TileEditor, read on the loop's thread.
unsafe fn open_tile(editor: *mut u8) -> Option<String> {
    // SAFETY: the caller's contract; the editor's tile and its two strings (`tile`).
    unsafe {
        let tile = *editor.add(tile_editor::TILE).cast::<*const u8>();
        if tile.is_null() {
            return None;
        }
        let name = text(tile.add(tile::NAME));
        (!name.is_empty()).then(|| format!("{}/{name}", text(tile.add(tile::FOLDER))))
    }
}

#[cfg(test)]
mod tests;
