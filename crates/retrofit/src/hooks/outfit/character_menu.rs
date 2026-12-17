//! The character menu's update slot (`build::GenderToggleSites`), which the main menu calls every frame whether the
//! character menu is open or not. While the menu's loaded byte is 0, the game's update reads the player's saved
//! character into the menu and dresses the main menu's scene in it, then sets the byte. Two changes share the slot:
//! after the community skins switch changes, the byte is cleared so the game reads the character again and shows the
//! new choice; and the gender toggle acts after each load (`gender_toggle`).

use std::mem;
use std::sync::OnceLock;

use super::gender_toggle::{SelectFn, Toggle};
use super::pieces;
use crate::game::build::{GenderToggleSites, MENU_LOADED};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::kill_switch;
use crate::module::Pinned;
use crate::patch::slot;

/// `void update(this)`: its body reads no argument besides the menu and sets no return value on any path. "C-unwind"
/// so an exception thrown by the game's update passes through the detour as if the slot still held the game's function.
type UpdateFn = unsafe extern "C-unwind" fn(menu: *mut u8);

static HOOK: OnceLock<Hook> = OnceLock::new();

struct Hook {
    game_update: UpdateFn,
    /// `None` with `gender_toggle=0`.
    toggle: Option<Toggle>,
    /// `pieces::take_menu_request`: whether the menu's character must be read again. A fake in tests, since the
    /// switch's request is process-wide.
    read_again: fn() -> bool,
    /// `kill_switch::tripped`; a fake in tests, since a tripped switch stays tripped for the process.
    tripped: fn() -> bool,
}

/// Points the character menu's update slot at the detour, which `_pinned` keeps loaded for good. The gender toggle is
/// included when `gender_toggle` is set.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and the game either does not run the menu's update yet
/// or runs it on one thread: the slot is swapped in one atomic step.
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &GenderToggleSites,
    gender_toggle: bool,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let update = address(sites.menu_update.rva)?;
    let slot = address(sites.menu_update_slot_rva)?;
    let select = address(sites.group_select.rva)?;
    // SAFETY: each address is the game function discovery matched against the reference body, of the type named.
    let (game_update, select) = unsafe {
        (
            mem::transmute::<usize, UpdateFn>(update),
            mem::transmute::<usize, SelectFn>(select),
        )
    };
    let hook = Hook {
        game_update,
        toggle: gender_toggle.then_some(Toggle { select }),
        read_again: pieces::take_menu_request,
        tripped: kill_switch::tripped,
    };
    HOOK.set(hook).map_err(|_| InstallError::AlreadyInstalled)?;
    let detour: UpdateFn = menu_update;
    // SAFETY: the vtable slot discovery found in the exe's .rdata, which stays mapped, holding the update; the detour
    // has the same signature and calls it.
    unsafe { slot::swap(slot as *mut usize, update, detour as usize) }
        .map_err(InstallError::at("the character menu's update slot"))
}

// # Safety
// Called by the game through CharacterCustomizationMenu's vtable, with the menu, on the main thread.
unsafe extern "C-unwind" fn menu_update(menu: *mut u8) {
    // The detour is reachable only through the slot, which is swapped after HOOK is set.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the caller's contract.
    unsafe { hook.update(menu) };
}

impl Hook {
    /// Runs the game's update of `menu`, forcing it to read the player's character again when requested, then the
    /// gender toggle.
    ///
    /// # Safety
    /// `menu` is a live character menu; on the main thread.
    unsafe fn update(&self, menu: *mut u8) {
        // SAFETY: the menu's loaded byte, which the update reads and sets (in the body discovery matched against the
        // reference).
        let loaded = unsafe { menu.add(MENU_LOADED) };
        if !(self.tripped)() && (self.read_again)() {
            // SAFETY: as above, on the update's own thread. If the game puts the load off, it still finds the byte at 0
            // on a later frame.
            unsafe { loaded.write(0) };
        }
        // SAFETY: as above.
        let before = unsafe { loaded.read() };
        // SAFETY: the game's own call with its original argument.
        unsafe { (self.game_update)(menu) };
        if (self.tripped)() {
            return;
        }
        if let Some(toggle) = &self.toggle {
            // SAFETY: the menu outlives its update; the caller's contract.
            unsafe { toggle.after_update(menu, before) };
        }
    }
}

#[cfg(test)]
mod tests;
