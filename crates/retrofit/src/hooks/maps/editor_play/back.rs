//! Restores the editor after a game started with Play.
//!
//! The click records the editor's camera and what it plays. Once the game's Exit has returned to the editor and the
//! editor has opened the same world or tile again (the World Builder through AutoOpen, at the last file Play pointed
//! it at; the Tile Builder at its last tile), the camera goes back where it was and the World Browser that AutoOpen
//! shows over the world is hidden. Each editor resets its camera whenever it opens a world or a tile, so without this
//! the player would lose their place. The Tile Builder's camera is handled in `tile::camera`.

use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use super::start::world_path;
use crate::game::build::EditorPlaySites;
use crate::game::build::editor::BOUNDS;
use crate::game::build::editor_play::editor::{BROWSER, CAMERA, CAMERA_FLOATS, CORE};
use crate::game::build::tile_editor;
use crate::hooks::InstallError;
use crate::log;

/// `void ShowBrowser(Browser*, bool shown)`.
type ShowBrowserFn = unsafe extern "C-unwind" fn(browser: *mut u8, shown: u8);

/// How long the editor may take to reopen the world or tile; after that the editor is left as it opened.
const OPEN_WITHIN: Duration = Duration::from_secs(120);

struct Calls {
    editor: usize,
    show_browser: ShowBrowserFn,
}

/// The editor's state when Play was clicked.
#[derive(Clone, Debug, PartialEq)]
pub enum Back {
    World(WorldBack),
    Tile(TileBack),
}

impl Back {
    pub fn world(&self) -> Option<&WorldBack> {
        match self {
            Self::World(world) => Some(world),
            Self::Tile(_) => None,
        }
    }

    pub fn tile(&self) -> Option<&TileBack> {
        match self {
            Self::Tile(tile) => Some(tile),
            Self::World(_) => None,
        }
    }
}

/// World Builder state: the world's path and bounds, and the camera's floats.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldBack {
    pub path: String,
    pub bounds: [i32; 4],
    pub camera: [f32; CAMERA_FLOATS],
}

/// Tile Builder state: the tile's path as the game names it, and the camera's floats.
#[derive(Clone, Debug, PartialEq)]
pub struct TileBack {
    pub tile: String,
    pub camera: [f32; tile_editor::CAMERA_FLOATS],
}

static CALLS: OnceLock<Calls> = OnceLock::new();
/// The editor the game in progress was started from.
static KEPT: Mutex<Option<Back>> = Mutex::new(None);
/// The editor being waited for since its game ended, and when it ended.
static AWAITED: Mutex<Option<(Back, Instant)>> = Mutex::new(None);
/// Held by every test that drives the two statics above, since tests run in parallel.
#[cfg(test)]
pub static TEST_STATICS: Mutex<()> = Mutex::new(());

/// # Safety
/// The sites are the ones discovery found in the loaded exe, and the function there has this signature.
pub unsafe fn set(
    sites: &EditorPlaySites,
    address: impl Fn(u32) -> Result<usize, InstallError>,
) -> Result<(), InstallError> {
    let calls = Calls {
        editor: address(sites.editor_instance_rva)?,
        // SAFETY: the caller's contract.
        show_browser: unsafe {
            std::mem::transmute::<usize, ShowBrowserFn>(address(sites.browser_show.rva)?)
        },
    };
    CALLS.set(calls).map_err(|_| InstallError::AlreadyInstalled)
}

/// Captures the World Builder's current camera and bounds, with the world `path` it plays.
///
/// # Safety
/// `editor` is the live editor instance.
pub unsafe fn capture_world(editor: *mut u8, path: String) -> Back {
    // SAFETY: the caller's contract; the camera's floats and the bounds' i32 (`build::editor_play::editor`).
    unsafe {
        Back::World(WorldBack {
            path,
            bounds: editor.add(BOUNDS).cast::<[i32; 4]>().read_unaligned(),
            camera: editor
                .add(CAMERA)
                .cast::<[f32; CAMERA_FLOATS]>()
                .read_unaligned(),
        })
    }
}

/// Records that a game was started from the editor `back`.
pub fn keep(back: Back) {
    *lock(&KEPT) = Some(back);
}

/// The game is returning to the editor; from now on the editor is waited for.
pub fn returning() {
    if let Some(back) = lock(&KEPT).take() {
        *lock(&AWAITED) = Some((back, Instant::now()));
    }
}

/// The game ended some other way, so there is nothing to wait for.
pub fn forget() {
    *lock(&KEPT) = None;
    *lock(&AWAITED) = None;
}

fn lock<T>(mutex: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs one editor frame's check of the awaited editor, if `pick` accepts it as this editor's. `put_back` restores
/// the camera once the editor has reopened the world or tile, and returns whether it did. After `OPEN_WITHIN` since
/// the game ended, the wait is dropped and `gave_up` logs why, whatever the editor has open: a camera restored much
/// later, on a later visit to the editor, would jump to a place the player has left behind.
pub fn settle_with<T>(
    pick: impl FnOnce(&Back) -> Option<&T>,
    put_back: impl FnOnce(&T) -> bool,
    gave_up: impl FnOnce(&T),
) {
    let mut awaited = lock(&AWAITED);
    let Some((back, since)) = awaited.as_ref() else {
        return;
    };
    let Some(back) = pick(back) else {
        return;
    };
    if since.elapsed() > OPEN_WITHIN {
        gave_up(back);
        *awaited = None;
    } else if put_back(back) {
        *awaited = None;
    }
}

/// Moves the awaited editor's start back as if its game had ended `ago` earlier.
#[cfg(test)]
pub fn backdate(ago: Duration) {
    if let Some((_, since)) = lock(&AWAITED).as_mut() {
        *since -= ago;
    }
}

pub fn open_within_text() -> String {
    format!("{} s", OPEN_WITHIN.as_secs())
}

/// Runs every World Builder frame: once the played world is open again, restores the camera and hides the browser.
///
/// # Safety
/// On the loop's thread, between the editor's updates.
pub unsafe fn settle() {
    let Some(calls) = CALLS.get() else {
        return;
    };
    let put_back = |back: &WorldBack| {
        // SAFETY: the caller's contract.
        if !unsafe { calls.reopened(back) } {
            return false;
        }
        // SAFETY: as above.
        unsafe { calls.put_back(back) };
        log::line(&format!(
            "editor play: back in the editor on {}, the camera where it was",
            back.path
        ));
        true
    };
    let gave_up = |back: &WorldBack| {
        log::line(&format!(
            "editor play: the editor did not open {} again within {} (AutoOpenLastFile off, or the world failed to open); pick it in the World Browser",
            back.path,
            open_within_text()
        ));
    };
    settle_with(Back::world, put_back, gave_up);
}

impl Calls {
    // Whether the editor has `back`'s world open with its bounds.
    //
    // # Safety
    // As for `settle`.
    unsafe fn reopened(&self, back: &WorldBack) -> bool {
        // SAFETY: the exe's own pointer to the editor and its fields, read between its updates.
        unsafe {
            let editor = *(self.editor as *const *mut u8);
            if editor.is_null() {
                return false;
            }
            let core = *editor.add(CORE).cast::<*mut u8>();
            if core.is_null()
                || editor.add(BOUNDS).cast::<[i32; 4]>().read_unaligned() != back.bounds
            {
                return false;
            }
            world_path(core).is_some_and(|path| (*path).bytes() == back.path.as_bytes())
        }
    }

    // # Safety
    // As for `settle`, once `reopened`.
    unsafe fn put_back(&self, back: &WorldBack) {
        // SAFETY: as in `reopened`; the editor rebuilds its camera from these floats on its next update.
        unsafe {
            let editor = *(self.editor as *const *mut u8);
            editor
                .add(CAMERA)
                .cast::<[f32; CAMERA_FLOATS]>()
                .write_unaligned(back.camera);
            let browser = *editor.add(BROWSER).cast::<*mut u8>();
            if !browser.is_null() {
                (self.show_browser)(browser, 0);
            }
        }
    }
}

#[cfg(test)]
mod tests;
