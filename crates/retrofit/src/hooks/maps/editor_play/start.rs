//! Starting the game. The button's click saves the world and looks it up as a content item, since a Creative game of
//! the author's own world needs the item's id and file. On its next frame the World Builder state fills the game's
//! start info with them, as the Creative menu's Create does, and requests the game.

use std::ffi::{CStr, CString};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use super::back::{self, Back};
use super::spawn::Spot;
use super::{off, on_disk, refused, save};
use crate::game::build::EditorPlaySites;
use crate::game::build::editor::{BOUNDS, EYE, TARGET};
use crate::game::build::editor_play::{
    CUSTOM_GAME_MODE, NO_SAVE_FILE, editor as instance, editor_core, item, state, world,
};
use crate::hooks::InstallError;
use crate::hooks::msvc::MsvcString;
use crate::log;

/// A content item's id, `UgcIdPair`: the Workshop's u64 and the 16-byte local id. The nil id is all zeros (the game
/// keeps it in .bss and never writes it).
#[repr(C, align(8))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContentId([u8; 24]);

/// `std::vector<UgcIdPair>`, empty: no mods.
type Mods = [usize; 3];

type SaveFn = unsafe extern "C-unwind" fn(core: *mut u8);
type SetLastOpenFn = unsafe extern "C-unwind" fn(editor: *mut u8, path: *const MsvcString);
type ByPathFn = unsafe extern "C-unwind" fn(
    manager: *mut u8,
    out: *mut SharedItem,
    path: *const MsvcString,
) -> *mut SharedItem;
type IdOfFn = unsafe extern "C-unwind" fn(item: *const u8, out: *mut ContentId) -> *mut ContentId;
type FillFn = unsafe extern "C-unwind" fn(
    name: *const MsvcString,
    mode: u32,
    data: *const MsvcString,
    custom_game: *const ContentId,
    world: *const ContentId,
    mods: *const Mods,
    start_info: *mut u8,
) -> u8;

/// The game's functions, the addresses of its editor and content manager pointers, and the players' content folder.
pub struct Calls {
    save: SaveFn,
    free: save::FreeFn,
    last_open_set: SetLastOpenFn,
    by_path: ByPathFn,
    id_of: IdOfFn,
    fill: FillFn,
    editor: usize,
    content_manager: usize,
    users: Option<PathBuf>,
}

impl Calls {
    /// # Safety
    /// The sites are the ones discovery found in the loaded exe, and the functions there have these signatures.
    pub unsafe fn at(
        sites: &EditorPlaySites,
        address: impl Fn(u32) -> Result<usize, InstallError>,
    ) -> Result<Self, InstallError> {
        // SAFETY: the caller's contract.
        unsafe {
            Ok(Self {
                save: std::mem::transmute::<usize, SaveFn>(address(sites.save.rva)?),
                free: std::mem::transmute::<usize, save::FreeFn>(address(sites.data_free.rva)?),
                last_open_set: std::mem::transmute::<usize, SetLastOpenFn>(address(
                    sites.last_open_set.rva,
                )?),
                by_path: std::mem::transmute::<usize, ByPathFn>(address(
                    sites.content_by_path.rva,
                )?),
                id_of: std::mem::transmute::<usize, IdOfFn>(address(sites.content_id.rva)?),
                fill: std::mem::transmute::<usize, FillFn>(address(sites.start_fill.rva)?),
                editor: address(sites.editor_instance_rva)?,
                content_manager: address(sites.content_manager_rva)?,
                users: on_disk::users_folder(),
            })
        }
    }
}

static CALLS: OnceLock<Calls> = OnceLock::new();
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

/// Drops a click that has not started yet: the editor is closing, and a later editor must not start it.
pub fn drop_pending() {
    *pending_slot() = None;
}

pub fn set(calls: Calls) -> Result<(), ()> {
    CALLS.set(calls).map_err(drop)
}

/// A saved world, ready to start.
struct Pending {
    file: String,
    id: ContentId,
    spot: Spot,
    back: Back,
}

/// Why a click starts nothing; written to the log and, more briefly, shown in the game.
#[derive(Debug, PartialEq)]
pub enum Refusal {
    Off,
    NoEditor,
    /// The save opened the game's Save As.
    NeverSaved,
    /// The world (by path) is outside every player's worlds, so there is no file to check the save against.
    NotInWorlds(String),
    /// The save left the file (by path) unchanged.
    NotWritten(PathBuf),
    NoContentManager,
    NoItem(String),
    NotAWorld(String, u32),
    /// The item's file is not `$CONTENT_<id>/<name>.world`.
    OddFile(String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Off => f.write_str("editor play: off for this run; Play starts nothing"),
            Self::NoEditor => f.write_str("editor play: no editor open; Play starts nothing"),
            Self::NeverSaved => f.write_str(
                "editor play: the world was never saved; the game asks where, then Play starts it",
            ),
            Self::NotInWorlds(path) => write!(
                f,
                "editor play: {path} is none of your worlds; save it there (Save As), then Play"
            ),
            Self::NotWritten(path) => write!(
                f,
                "editor play: the save did not write {} (the game's log says why); Play starts nothing",
                path.display()
            ),
            Self::NoContentManager => {
                f.write_str("editor play: the game's content is not loaded; Play starts nothing")
            }
            Self::NoItem(path) => write!(
                f,
                "editor play: {path} is no world of the game's content; save it in your worlds (Save As), then Play"
            ),
            Self::NotAWorld(path, kind) => write!(
                f,
                "editor play: {path} is content of kind {kind}, no world; Play starts nothing"
            ),
            Self::OddFile(file) => write!(
                f,
                "editor play: the world's file {file:?} is not one a game opens; Play starts nothing"
            ),
        }
    }
}

const NOT_WRITTEN: &CStr = c"The game could not write this world's file. Check that the disk has room and the file is not read-only or in use, then press Play again.";
const NOT_IN_WORLDS: &CStr = c"Play starts only worlds saved among your own. Save this one there first (File, Save As), then press Play again.";

impl Refusal {
    /// The text for the game's popup; `None` when the game shows a dialog of its own.
    fn words(&self) -> Option<&'static CStr> {
        match self {
            Self::NeverSaved => None,
            Self::NotInWorlds(_) | Self::NoItem(_) | Self::NotAWorld(..) => Some(NOT_IN_WORLDS),
            Self::NotWritten(_) => Some(NOT_WRITTEN),
            Self::Off | Self::NoEditor | Self::NoContentManager | Self::OddFile(_) => {
                Some(refused::SEE_LOG)
            }
        }
    }
}

/// The button's click: saves the world and queues it for the next frame to start, or reports why not. The game's
/// functions run between ours here and may throw, so none of this is guarded.
pub fn request() {
    match prepare() {
        Ok(pending) => {
            log::line(&format!(
                "editor play: saved; {} starts as a Creative game at ({:.0}, {:.0})",
                pending.file, pending.spot.x, pending.spot.y
            ));
            *pending_slot() = Some(pending);
        }
        Err(refusal) => {
            log::line(&refusal.to_string());
            if let Some(words) = refusal.words() {
                // SAFETY: the click runs on the editor's GUI update.
                unsafe { refused::tell(words) };
            }
        }
    }
}

fn prepare() -> Result<Pending, Refusal> {
    if off() {
        return Err(Refusal::Off);
    }
    let calls = CALLS.get().ok_or(Refusal::Off)?;
    // SAFETY: the click runs on the editor's GUI update, as the File menu's Save does.
    unsafe { calls.prepare() }
}

fn pending_slot() -> std::sync::MutexGuard<'static, Option<Pending>> {
    PENDING.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Calls {
    // # Safety
    // On the editor's GUI update.
    unsafe fn prepare(&self) -> Result<Pending, Refusal> {
        // SAFETY: the exe's pointer to the editor and the editor's fields, read while it runs.
        let editor = unsafe { *(self.editor as *const *mut u8) };
        if editor.is_null() {
            return Err(Refusal::NoEditor);
        }
        // SAFETY: as above.
        let core = unsafe { *editor.add(instance::CORE).cast::<*mut u8>() };
        if core.is_null() {
            return Err(Refusal::NoEditor);
        }
        // SAFETY: the core's world (the save's digest pins the offset).
        let path = unsafe { world_path(core) }.ok_or(Refusal::NoEditor)?;
        // SAFETY: the world's std::string, alive as long as the editor.
        let path_text = String::from_utf8_lossy(unsafe { (*path).bytes() }).into_owned();
        if path_text.is_empty() {
            // SAFETY: the save the File menu calls, which opens Save As for a world with no path.
            unsafe { (self.save)(core) };
            return Err(Refusal::NeverSaved);
        }
        // Checked before saving, so Play never writes a world it would then refuse (a Workshop item, say).
        let files = self
            .users
            .as_deref()
            .map(|users| world_files(users, &path_text))
            .unwrap_or_default();
        if files.is_empty() {
            return Err(Refusal::NotInWorlds(path_text));
        }
        let before = on_disk::Before::of(files);
        // SAFETY: the core's world, which `world_path` found there.
        let world = unsafe { open_world(core) }.ok_or(Refusal::NoEditor)?;
        let mut unwritten = None;
        // SAFETY: the caller's contract; the save the File menu calls, which leaves a saved world in place.
        unsafe {
            save::written(world, self.free, || {
                (self.save)(core);
                unwritten = before.unwritten();
                unwritten.is_none()
            });
        }
        if let Some(file) = unwritten {
            return Err(Refusal::NotWritten(file));
        }
        // SAFETY: the exe's pointer to the manager.
        let manager = unsafe { *(self.content_manager as *const *mut u8) };
        if manager.is_null() {
            return Err(Refusal::NoContentManager);
        }
        let mut shared = SharedItem::EMPTY;
        // SAFETY: the lookup called as the editor's checked open calls it, with the world's path.
        unsafe { (self.by_path)(manager, &mut shared, path) };
        // SAFETY: the item the lookup returned, held by `shared` until released.
        let found = unsafe { self.world_of(&shared, &path_text) };
        // SAFETY: the reference the lookup took for us.
        unsafe { shared.release() };
        let (file, id) = found?;
        // SAFETY: the setter called as the checked open calls it, so the editor reopens this world when it starts.
        unsafe { (self.last_open_set)(editor, path) };
        // SAFETY: the editor's camera and bounds, read while it runs.
        let spot = unsafe {
            Spot::under_camera(
                editor.add(EYE).cast::<[f32; 3]>().read_unaligned(),
                editor.add(TARGET).cast::<[f32; 2]>().read_unaligned(),
                editor.add(BOUNDS).cast::<[i32; 4]>().read_unaligned(),
            )
        };
        // SAFETY: as above.
        let back = unsafe { back::capture_world(editor, path_text) };
        Ok(Pending {
            file,
            id,
            spot,
            back,
        })
    }

    // The item's file and id, if it is a world a game can open.
    //
    // # Safety
    // `shared` holds a live item or none.
    unsafe fn world_of(
        &self,
        shared: &SharedItem,
        path: &str,
    ) -> Result<(String, ContentId), Refusal> {
        if shared.item.is_null() {
            return Err(Refusal::NoItem(path.to_owned()));
        }
        // SAFETY: the live item (the checked open's digest pins the kind offset).
        let kind = unsafe { shared.item.add(item::KIND).cast::<u32>().read() };
        if kind != item::WORLD {
            return Err(Refusal::NotAWorld(path.to_owned(), kind));
        }
        // SAFETY: the item's std::string.
        let file = unsafe { (*shared.item.add(item::WORLD_FILE).cast::<MsvcString>()).bytes() };
        let file = world_file(file)
            .ok_or_else(|| Refusal::OddFile(String::from_utf8_lossy(file).into_owned()))?;
        let mut id = ContentId::default();
        // SAFETY: reads the item's id as the checked open does.
        unsafe { (self.id_of)(shared.item, &mut id) };
        Ok((file.to_owned(), id))
    }
}

// Every player's file for the world at `path` (`$CONTENT_<id>/<name>.world`); a save writes one of them.
fn world_files(users: &Path, path: &str) -> Vec<PathBuf> {
    path.rsplit_once('/')
        .map(|(folder, name)| on_disk::copies(users, on_disk::Kind::Worlds, folder, name))
        .unwrap_or_default()
}

// The world's file path, the std::string the world holds, if the core has a world.
//
// # Safety
// `core` is the live editor core.
pub unsafe fn world_path(core: *mut u8) -> Option<*const MsvcString> {
    // SAFETY: the caller's contract; the world's path field.
    unsafe { open_world(core).map(|world| world.add(world::PATH).cast_const().cast()) }
}

// # Safety
// `core` is the live editor core.
unsafe fn open_world(core: *mut u8) -> Option<*mut u8> {
    // SAFETY: the caller's contract; the core's pointer to its world's holder.
    let holder = unsafe { *core.add(editor_core::WORLD).cast::<*const *mut u8>() };
    if holder.is_null() {
        return None;
    }
    // SAFETY: the holder's world.
    let world = unsafe { *holder };
    (!world.is_null()).then_some(world)
}

/// The item's file, if a game accepts it in the form the Creative menu passes: `$CONTENT_<id>/<name>.world`. It goes
/// into the start's JSON verbatim, so it must hold nothing JSON would need to escape. Names in any script are
/// accepted: they are UTF-8, which a JSON string holds as is (a Cyrillic world name must start like any other).
pub fn world_file(file: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(file).ok()?;
    let fits = text.starts_with("$CONTENT_")
        && text.ends_with(".world")
        && !text
            .chars()
            .any(|unit| unit.is_control() || unit == '"' || unit == '\\');
    fits.then_some(text)
}

/// The start data, as the Creative menu writes it for the author's own world.
pub fn start_data(file: &str) -> String {
    format!("{{\"worldFile\":\"{file}\"}}")
}

/// Fills the start info for a requested Play and asks the World Builder state for the game. Returns the player's spot
/// and the editor state to restore, or `None` when nothing was requested or the game refused.
///
/// # Safety
/// `world_builder` is the World Builder state the loop asks for its next state, on the loop's thread.
pub unsafe fn begin(world_builder: *mut u8) -> Option<(Spot, Back)> {
    let pending = pending_slot().take()?;
    if off() {
        log::line(&Refusal::Off.to_string());
        return None;
    }
    // SAFETY: the caller's contract; the next-state field is where the state's slot reads it (the slot's digest pins
    // the offset).
    unsafe { FROM_WORLD_BUILDER.ask(world_builder, &pending.file, &pending.file, &pending.id) }
        .then_some((pending.spot, pending.back))
}

const FROM_WORLD_BUILDER: GameFrom = GameFrom {
    feature: "editor play",
    state: "the World Builder state",
    next: state::NEXT,
};

/// An editor game state that Play starts a game from.
pub struct GameFrom {
    /// The feature and the state as the log names them.
    pub feature: &'static str,
    pub state: &'static str,
    /// Offset of the state's next-state field.
    pub next: usize,
}

impl GameFrom {
    /// Fills the start info of `game_state` for `file` and asks the state for the game, as the menu's Create does.
    /// Returns false, logging the reason, when the game refuses the start. `played` names what was to start in the
    /// log.
    ///
    /// # Safety
    /// As for `fill_start`; `game_state` is of this kind.
    pub unsafe fn ask(
        &self,
        game_state: *mut u8,
        file: &str,
        played: &str,
        id: &ContentId,
    ) -> bool {
        let Self { feature, state, .. } = self;
        // SAFETY: the caller's contract.
        match unsafe { fill_start(game_state, file, id) } {
            Filled::Yes => {}
            Filled::NoStartInfo => {
                log::line(&format!(
                    "{feature}: {state} has no start info; Play starts nothing"
                ));
                return false;
            }
            Filled::Refused => {
                log::line(&format!(
                    "{feature}: the game refused to start {played}; the game's own message says why"
                ));
                return false;
            }
        }
        // SAFETY: the caller's contract.
        unsafe { game_state.add(self.next).cast::<u32>().write(state::GAME) };
        true
    }
}

// What `fill_start` did.
#[derive(Debug, PartialEq, Eq)]
enum Filled {
    Yes,
    /// The state has no start info to fill.
    NoStartInfo,
    /// The game refused the start (its own message says why), or editor play is not installed.
    Refused,
}

/// Fills the start info `game_state` shares for a Creative game of `file` (from `world_file`) with no save file and
/// content id `id`, as the Creative menu's Create does for the author's own world.
///
/// # Safety
/// `game_state` is a live GameState, on the loop's thread between frames.
unsafe fn fill_start(game_state: *mut u8, file: &str, id: &ContentId) -> Filled {
    let Some(calls) = CALLS.get() else {
        return Filled::Refused;
    };
    // SAFETY: the state's shared start info (a GameState's).
    let start_info = unsafe { *game_state.add(state::START_INFO).cast::<*mut u8>() };
    if start_info.is_null() {
        return Filled::NoStartInfo;
    }
    let Ok(data) = CString::new(start_data(file)) else {
        return Filled::Refused;
    };
    let name = MsvcString::over(NO_SAVE_FILE);
    let data_string = MsvcString::over(&data);
    let nil = ContentId::default();
    let mods: Mods = [0; 3];
    // SAFETY: the fill with the arguments the Creative menu's Create passes; it copies the strings before returning.
    let filled = unsafe {
        (calls.fill)(
            &name,
            CUSTOM_GAME_MODE,
            &data_string,
            &nil,
            id,
            &mods,
            start_info,
        )
    };
    if filled == 0 {
        Filled::Refused
    } else {
        Filled::Yes
    }
}

/// Why `content_id` gives no id.
#[derive(Debug, PartialEq, Eq)]
pub enum NoContent {
    /// The game's content is not loaded (or editor play is not installed).
    Manager,
    /// The game has no item at that path.
    Item,
}

/// The id of the content item the game has at `path`, written in the game's form (`$CONTENT_<id>/<file>`).
///
/// # Safety
/// On the main thread, while the game's content manager lives.
pub unsafe fn content_id(path: &std::ffi::CStr) -> Result<ContentId, NoContent> {
    let calls = CALLS.get().ok_or(NoContent::Manager)?;
    // SAFETY: the exe's pointer to the manager.
    let manager = unsafe { *(calls.content_manager as *const *mut u8) };
    if manager.is_null() {
        return Err(NoContent::Manager);
    }
    let path = MsvcString::over(path);
    let mut shared = SharedItem::EMPTY;
    // SAFETY: the lookup called as the checked open calls it.
    unsafe { (calls.by_path)(manager, &mut shared, &path) };
    let id = (!shared.item.is_null()).then(|| {
        let mut id = ContentId::default();
        // SAFETY: the live item the lookup returned, held by `shared`.
        unsafe { (calls.id_of)(shared.item, &mut id) };
        id
    });
    // SAFETY: the reference the lookup took for us.
    unsafe { shared.release() };
    id.ok_or(NoContent::Item)
}

/// `std::shared_ptr<Item>`: the item and its control block.
#[repr(C)]
pub struct SharedItem {
    item: *const u8,
    control: *mut ControlBlock,
}

/// MSVC's `_Ref_count_base`: `_Destroy` and `_Delete_this` first in its vtable, then the use and weak counts.
#[repr(C)]
struct ControlBlock {
    vtable: *const [unsafe extern "C-unwind" fn(*mut ControlBlock); 2],
    uses: AtomicI32,
    weaks: AtomicI32,
}

impl SharedItem {
    const EMPTY: Self = Self {
        item: std::ptr::null(),
        control: std::ptr::null_mut(),
    };

    // Releases the reference, as `~shared_ptr` does.
    //
    // # Safety
    // The pointer is empty or owns a reference.
    unsafe fn release(&mut self) {
        let control = std::mem::replace(&mut self.control, std::ptr::null_mut());
        self.item = std::ptr::null();
        if control.is_null() {
            return;
        }
        // SAFETY: the caller's contract: a live control block whose counts include ours.
        unsafe {
            if (*control).uses.fetch_sub(1, Ordering::AcqRel) == 1 {
                ((*(*control).vtable)[0])(control);
                if (*control).weaks.fetch_sub(1, Ordering::AcqRel) == 1 {
                    ((*(*control).vtable)[1])(control);
                }
            }
        }
    }
}

// The layouts the start passes must match the menu's Create.
const _: () = assert!(size_of::<SharedItem>() == 16 && size_of::<ContentId>() == 24);

#[cfg(test)]
mod tests;
