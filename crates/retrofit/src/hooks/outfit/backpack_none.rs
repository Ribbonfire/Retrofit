//! The "None" tile in the character menu's Backpack grid (`game::build::backpack_none`). One byte in the game's item
//! list turns the `je` that adds the Empty entry for Hats into a `jae`, so Backpack gets the entry too. No code of
//! ours runs after that: the game draws the tile, saves the pick and keeps a nil slot by its own rules. The byte can
//! change while the game runs (`patch::byte`): on a late load, and when the kill switch restores it.

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::game::build::{BackpackNoneSites, JAE_REL8, JE_REL8};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::kill_switch;
use crate::patch::byte;

/// The `je`'s address once patched, 0 before. Both this and the kill switch's flag are stored, then the other loaded,
/// all SeqCst, so an install and a trip racing each other cannot both miss the other.
static WRITTEN: AtomicUsize = AtomicUsize::new(0);

/// Gives Backpack the Empty entry.
///
/// # Safety
/// `sites` were found in `image`, the loaded exe, which stays mapped.
pub unsafe fn install(image: &Image, sites: &BackpackNoneSites) -> Result<(), InstallError> {
    let rva = sites.je_rva().ok_or(InstallError::Shape(
        "the bytes found for the item list's category test are not that test",
    ))?;
    let je = image.address(rva).ok_or(InstallError::OutsideImage)?;
    // SAFETY: `je` is the first byte of a `je rel8` in the loaded exe (`je_rva` checked the bytes discovery read
    // there), which only runs as code; `jae rel8` is as long and takes the same rel8.
    unsafe { byte::replace(je.cast_mut(), JE_REL8, JAE_REL8) }
        .map_err(InstallError::at("the item list's jump"))?;
    WRITTEN.store(je as usize, Ordering::SeqCst);
    // A trip before the store found nothing to restore, so restore it here.
    if kill_switch::tripped() {
        give_back();
    }
    Ok(())
}

/// Restores the game's `je`; the kill switch calls it after a trip. Backpack loses the tile the next time the menu is
/// filled, and a player who picked None keeps it, as the game keeps any nil slot.
pub fn give_back() {
    let je = WRITTEN.load(Ordering::SeqCst);
    if je != 0 {
        // SAFETY: the byte `install` wrote in the loaded exe, which stays mapped and only runs as code; both jumps
        // have the same length and operand. A byte that no longer holds our `jae` is left alone.
        let _ = unsafe { byte::replace(je as *mut u8, JAE_REL8, JE_REL8) };
    }
}
