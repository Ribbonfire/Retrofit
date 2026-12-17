//! Hooks MainMenuRootGui's update slot, shared by the menu popup (`hooks::popup`), Retrofit's menu line
//! (`hooks::menu_line`) and the MODS button (`hooks::mods_menu`). The first to install points the slot at `update`,
//! which calls the game's update and then each of `FOLLOWERS`; a follower whose module is not installed does nothing.
//! The rest run whenever the slot is hooked: speed-ups back on for the menu, Workshop subscriptions, and the end of a
//! map editor Play or a new version's trial. No follower may let a panic escape into the game's code.

use std::ffi::c_void;
use std::mem;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::game::build::Site;
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::maps::editor_play;
use crate::hooks::{menu_line, mods_menu, popup};
use crate::module::Pinned;
use crate::patch::slot;

/// "C-unwind" lets an exception from the game's own update pass through `update` as if the slot held the game's.
type UpdateFn = unsafe extern "C-unwind" fn(menu: *mut c_void, dt: f32);
/// Runs after the game's update, with the menu and the update's seconds.
type FollowFn = unsafe fn(menu: *mut c_void, dt: f32);
/// Points a slot that holds `expected` at `new`: `slot::swap` for the game's slot, a fake in the tests.
type SwapFn = unsafe fn(slot: *mut usize, expected: usize, new: usize) -> Result<(), String>;

/// What runs after the game's update, in this order.
const FOLLOWERS: [FollowFn; 7] = [
    leave_world,
    popup::after_update,
    menu_line::after_update,
    mods_menu::after_update,
    read_subscriptions,
    end_editor_play,
    end_trial,
];

static SLOT: SharedSlot = SharedSlot::new();
static RAN: AtomicBool = AtomicBool::new(false);

/// The slot's single swap, shared by every install.
struct SharedSlot {
    /// The game's own update from the slot. Set before the slot is swapped, so the detour always finds it.
    original: OnceLock<UpdateFn>,
    swapped: OnceLock<Swapped>,
}

/// The swap: the slot, the update it held, and the outcome (with the reason when it failed).
#[derive(Debug)]
struct Swapped {
    slot: usize,
    original: usize,
    outcome: Result<(), String>,
}

/// Points the main menu's update slot at `slot_rva` from the game's update at `game_update` to `update`, which
/// `_pinned` keeps loaded for good. The swap happens once per process; later installs get the first one's outcome.
///
/// # Safety
/// `image` is the loaded exe in which discovery found the slot and the update.
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    slot_rva: u32,
    game_update: &Site,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let original = address(game_update.rva)?;
    let slot = address(slot_rva)?;
    // SAFETY: the caller's contract: a vtable slot in the exe's .rdata, which stays mapped, holding the main menu's
    // update, which discovery identified by its reference body.
    unsafe { SLOT.swap_once(slot, original, self::update, swap_slot) }
        .map_err(InstallError::at("the main menu's update slot"))
}

/// `slot::swap` with its error turned into a string.
///
/// # Safety
/// As for `slot::swap`.
unsafe fn swap_slot(slot: *mut usize, expected: usize, new: usize) -> Result<(), String> {
    // SAFETY: the caller's contract.
    unsafe { slot::swap(slot, expected, new) }.map_err(|error| error.to_string())
}

impl SharedSlot {
    const fn new() -> Self {
        Self {
            original: OnceLock::new(),
            swapped: OnceLock::new(),
        }
    }

    /// Swaps `slot` from `original` to `detour` with `swap` on the first call, keeping `original` for the detour.
    /// Later calls get the first call's outcome, or an error if they name another slot or update.
    ///
    /// # Safety
    /// `slot` is a pointer cell that stays mapped and holds `original`, a function of type `UpdateFn`. `swap` writes
    /// it the way `slot::swap` does.
    unsafe fn swap_once(
        &self,
        slot: usize,
        original: usize,
        detour: UpdateFn,
        swap: SwapFn,
    ) -> Result<(), String> {
        let swapped = self.swapped.get_or_init(|| {
            // SAFETY: the caller's contract.
            let game = unsafe { mem::transmute::<usize, UpdateFn>(original) };
            // Only this closure sets `original`, and it runs once.
            let _ = self.original.set(game);
            Swapped {
                slot,
                original,
                // SAFETY: the caller's contract; `detour` has the slot's signature and finds `original` already set.
                outcome: unsafe { swap(slot as *mut usize, original, detour as usize) },
            }
        });
        if (swapped.slot, swapped.original) != (slot, original) {
            return Err(format!(
                "taken at {:#x} from {:#x} already, not at {slot:#x} from {original:#x}",
                swapped.slot, swapped.original
            ));
        }
        swapped.outcome.clone()
    }
}

// # Safety
// Called through MainMenuRootGui's vtable slot, the way the menu state calls the menu's update, on the main thread.
unsafe extern "C-unwind" fn update(menu: *mut c_void, dt: f32) {
    let Some(&game) = SLOT.original.get() else {
        return;
    };
    // SAFETY: the caller's contract; the followers get the menu whose update just ran.
    unsafe { run(game, &FOLLOWERS, menu, dt) };
    RAN.store(true, Ordering::Relaxed);
}

// Runs first, so the menu line shows the speed-ups as they are in the menu.
fn leave_world(_menu: *mut c_void, _dt: f32) {
    crate::speed_up::worlds::at_menu();
}

/// Reads the player's Workshop subscriptions at the main menu, on the game's thread (`crate::subscriptions`).
fn read_subscriptions(_menu: *mut c_void, _dt: f32) {
    crate::subscriptions::after_update();
}

fn end_editor_play(_menu: *mut c_void, _dt: f32) {
    editor_play::at_menu();
}

fn end_trial(_menu: *mut c_void, dt: f32) {
    crate::trial::at_menu(dt);
}

/// Whether the slot points at `update`, so that code waiting for the menu will get to run.
pub fn is_hooked() -> bool {
    (SLOT.swapped.get()).is_some_and(|swapped| swapped.outcome.is_ok())
}

/// Whether the main menu has run an update through the hook. By then the game has long since started Steam.
pub fn has_run() -> bool {
    RAN.load(Ordering::Relaxed)
}

/// Calls the game's update `game` for `menu` over `dt` seconds, then each of `followers`.
///
/// # Safety
/// As for `update`: `game` is the slot's own function, and each follower may be called right after it.
unsafe fn run(game: UpdateFn, followers: &[FollowFn], menu: *mut c_void, dt: f32) {
    // SAFETY: the game's own update, called as the slot would have called it.
    unsafe { game(menu, dt) };
    for follow in followers {
        // SAFETY: the caller's contract.
        unsafe { follow(menu, dt) };
    }
}

#[cfg(test)]
mod tests;
