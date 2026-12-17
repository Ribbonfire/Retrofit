//! Play from the World Builder (`game::build::editor_play`).
//!
//! A Play button sits on the editor's toolbar right after Redo. Its click saves the world as File > Save does, except
//! that the file is written every time (`save`). A world that was never saved gets the game's own Save As and no
//! game; Play is pressed again once it is saved. A saved world starts as a Creative game of that world with no save
//! file, the player standing on the ground under the editor's camera and facing where it looked. The game's Exit
//! returns to the editor, which reopens the world by itself (AutoOpenLastFile, which Play points at it); the camera
//! then goes back where it was, and the World Browser that AutoOpen shows over the world is hidden. On the way back
//! the render culling drops the game's nodes, which the game frees while the editor runs (`culling`).
//!
//! The Tile Builder gets the same button through the same parts (`tile`). A click that starts nothing explains why in
//! the game's own popup (`refused`). Once the kill switch trips, a button already on a toolbar starts nothing and an
//! editor built afterwards has no button.

mod back;
mod button;
mod culling;
pub mod icon;
mod on_disk;
mod refused;
mod save;
mod spawn;
mod start;
mod states;
#[cfg(test)]
mod test_editor;
mod tile;

use std::ffi::CString;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use self::icon::Icon;
pub use self::states::at_menu;
pub use self::tile::frame as tile_frame;
use crate::game::build::{EditorPlaySites, TilePlaySites};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::game_popup::GamePopup;
use crate::{kill_switch, log};

/// Set by the kill switch or by a panic in our code: nothing more starts from the editor.
static OFF: AtomicBool = AtomicBool::new(false);

/// Whether the spawn under the camera is installed (without it the player starts where the game puts a new player),
/// and whether the first toolbar build registers Retrofit's folder with the game (the Tile Builder's Play puts its
/// world there).
pub struct Installed {
    pub spawn: Result<(), spawn::InstallError>,
    pub folder: bool,
}

/// Swaps the two states' next-state slots and the spawn's bindings, then adds the button through Redo's add call. The
/// button uses our icon from `icon_folder` (written by `icon::write`) when there is one and discovery found the folder
/// registration, and the game's icon otherwise. A click that starts nothing explains why through `popup`.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs the toolbar's build or the
/// game's Lua yet (`call::retarget`, `slot::swap`).
pub unsafe fn install(
    image: &Image,
    sites: &EditorPlaySites,
    icon_folder: Option<CString>,
    popup: Option<GamePopup>,
) -> Result<Installed, InstallError> {
    if popup.is_some_and(|popup| !refused::set(popup)) {
        return Err(InstallError::AlreadyInstalled);
    }
    let address = |rva: u32| image.place(rva).ok_or(InstallError::OutsideImage);
    // SAFETY: the functions discovery matched against the reference bodies, with these signatures.
    let calls = unsafe { start::Calls::at(sites, address)? };
    start::set(calls).map_err(|()| InstallError::AlreadyInstalled)?;
    // SAFETY: as above.
    unsafe { back::set(sites, address)? };
    // SAFETY: as above.
    unsafe { culling::set(&sites.culling, address)? };
    // The way back goes in first, so a game started from the editor can always return.
    // SAFETY: the slots discovery found in the exe's vtables, holding the functions it found (the caller's contract).
    unsafe {
        states::swap_play_state(
            address(sites.play_state_slot_rva)?,
            address(sites.play_state_next.rva)?,
        )
        .map_err(InstallError::at("PlayState's next state"))?;
        states::swap_world_builder(
            address(sites.world_builder_slot_rva)?,
            address(sites.world_builder_next.rva)?,
        )
        .map_err(InstallError::at("the World Builder's next state"))?;
    }
    // SAFETY: the tables discovery found in .rdata; the game's Lua does not register them yet (the caller's contract).
    let spawn = unsafe { spawn::install(image, &sites.bindings) };
    let icon = match (&sites.icon_folder, icon_folder) {
        // SAFETY: the register and the pointer discovery found in the loaded exe.
        (Ok(folder_sites), Some(folder)) => unsafe {
            Icon::ours(folder_sites, |rva| address(rva).ok(), folder)
        }
        .unwrap_or_else(|| {
            log::line(
                "editor play: the icon folder's register or pointer lies outside the game's exe (a Retrofit bug); the Play button has the game's play icon",
            );
            Icon::Game
        }),
        _ => Icon::Game,
    };
    let folder = matches!(icon, Icon::Ours { .. });
    // SAFETY: the toolbar's functions discovery found, of these types.
    let toolbar = unsafe { button::Toolbar::at(sites, address, icon)? };
    // SAFETY: the verified call in the exe's code, which stays loaded; no thread runs it yet (the caller's contract).
    unsafe { button::install(address(sites.redo_add_call.rva)?, toolbar) }?;
    if kill_switch::tripped() {
        give_back();
    }
    Ok(Installed { spawn, folder })
}

/// Adds the button to the Tile Builder's toolbar through its last add call, after `install` has done the World
/// Builder's. The helper world goes into `folder` (`DLLModules\Retrofit`).
///
/// # Safety
/// As for `install`, with the Tile Builder's sites.
pub unsafe fn install_tile(
    image: &Image,
    sites: &TilePlaySites,
    folder: &Path,
) -> Result<(), InstallError> {
    let address = |rva: u32| image.place(rva).ok_or(InstallError::OutsideImage);
    // SAFETY: the functions discovery matched against the reference bodies, with these signatures.
    unsafe { tile::set(sites, address, folder)? };
    // SAFETY: the verified call in the exe's code, which stays loaded; no thread runs it yet (the caller's contract).
    unsafe { button::install_tile(address(sites.toolbar_last_add_call.rva)?) }
}

/// From now on the button starts nothing; a game already started still returns to the editor.
pub fn give_back() {
    OFF.store(true, Ordering::SeqCst);
}

fn off() -> bool {
    OFF.load(Ordering::SeqCst) || kill_switch::tripped()
}

// Runs our side of a hook. A panic turns the feature off for the run but never takes the game down. The game's
// functions may throw, so none of them is called in here (`hooks::mygui`).
fn guarded<T>(fallback: T, ours: impl FnOnce() -> T) -> T {
    panic::catch_unwind(AssertUnwindSafe(ours)).unwrap_or_else(|_| {
        if !OFF.swap(true, Ordering::SeqCst) {
            log::line("editor play: off for this run, Retrofit's code panicked");
        }
        fallback
    })
}

#[cfg(test)]
mod tests;
