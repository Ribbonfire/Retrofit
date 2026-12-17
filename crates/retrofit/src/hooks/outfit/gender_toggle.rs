//! Selects the character menu's Male or Female button to match the character the menu shows
//! (`build::GenderToggleSites`). The game selects one when it builds the menu, from the customization the menu holds
//! at that moment, but loads the player's own customization only later, in the menu's update. A menu built before that
//! load kept Male selected for a female character: framed, its icon lit, and the radio group's current button. Once the
//! game's update (`character_menu`) has loaded the player's customization, the group selects the button for its gender
//! byte, exactly as a click on that button would. This happens once per load; after that the buttons' own clicks
//! select.

use std::ffi::c_void;
use std::mem;

use crate::game::build::{
    GROUP_BUTTONS, MENU_CHARACTER, MENU_GENDER_GROUP, MENU_LOADED, character,
};

/// `void select(this, Button*)`: frames the group's new current button and lights its icon, restores the previous one,
/// then calls the group's callback (an empty lambda in the character menu).
pub type SelectFn = unsafe extern "C-unwind" fn(group: *mut u8, button: *mut c_void);

/// The group's buttons: Male, then Female, in the order the build hands them over.
const BUTTONS: usize = 2;

pub struct Toggle {
    pub select: SelectFn,
}

impl Toggle {
    /// Selects the button matching the loaded character, after the game's update of `menu` that found the loaded byte
    /// at `before`.
    ///
    /// # Safety
    /// `menu` is a live character menu whose update has just run; on the main thread.
    pub unsafe fn after_update(&self, menu: *mut u8, before: u8) {
        // SAFETY: the menu's loaded byte, which the update writes after every call it makes, and the gender byte of the
        // customization the update has just loaded at MENU_CHARACTER.
        let (after, gender) = unsafe {
            (
                menu.add(MENU_LOADED).read(),
                menu.add(MENU_CHARACTER + character::GENDER).read(),
            )
        };
        let Some(at) = loaded_button(before, after, gender) else {
            return;
        };
        // SAFETY: the menu's gender group, which its build makes and keeps (in the build's body discovery matched
        // against the reference).
        let Some((group, buttons)) = (unsafe { gender_group(menu) }) else {
            return;
        };
        let button = buttons[at];
        if !button.is_null() {
            // SAFETY: the group's own select with one of its own buttons, as their clicks call it, on the main thread.
            unsafe { (self.select)(group, button) };
        }
    }
}

// The menu's gender group and its two buttons, Male then Female, if the build has made the group with exactly those two.
//
// # Safety
// `menu` is a live character menu.
unsafe fn gender_group(menu: *mut u8) -> Option<(*mut u8, [*mut c_void; BUTTONS])> {
    // SAFETY: the caller's contract; the shared_ptr's pointer, null before the build.
    let group = unsafe { menu.add(MENU_GENDER_GROUP).cast::<*mut u8>().read() };
    if group.is_null() {
        return None;
    }
    // SAFETY: the group's button vector, begin then end, which the group keeps from its construction on.
    let (begin, end) = unsafe {
        let vector = group.add(GROUP_BUTTONS).cast::<*mut *mut c_void>();
        (vector.read(), vector.add(1).read())
    };
    let bytes = (end as usize).wrapping_sub(begin as usize);
    if begin.is_null() || bytes != BUTTONS * mem::size_of::<*mut c_void>() {
        return None;
    }
    // SAFETY: the vector's two live elements, copied out before any game code runs again.
    Some((group, unsafe { [begin.read(), begin.add(1).read()] }))
}

/// The index of the button to select, given the menu's loaded byte before and after an update. Only the update that
/// loaded the player's customization selects one; `gender` is that customization's gender byte (0 male, anything else
/// female, as the build reads it).
fn loaded_button(before: u8, after: u8, gender: u8) -> Option<usize> {
    (before == 0 && after != 0).then_some(usize::from(gender != 0))
}

#[cfg(test)]
mod tests;
