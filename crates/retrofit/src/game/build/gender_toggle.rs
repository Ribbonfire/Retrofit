//! The character menu's Male and Female buttons. The menu's build (CharacterCustomizationGui's vf1) selects one of them
//! by the gender byte of the customization it holds at that moment, then hands both to a radio group, Male first. The
//! group (the game's CompoundButton) takes the selected button as its current one, frames it and makes the buttons'
//! icons follow.
//!
//! The menu's update (CharacterCustomizationMenu's vf9) loads the player's own customization only later, once the
//! preview is up, and never selects again. A menu built before that load frames Male for a female character, and the
//! group keeps Male as its current button. The group's select, which the buttons' clicks call, moves the frame, the
//! icons and the current button together; the character menu's group passes it an empty callback.
//!
//! The menu derives from the GUI, with one vtable each at offset 0.

use super::Site;

/// CharacterCustomizationGui's `build(this)`, where discovery's route to the gender group starts.
#[cfg(test)]
pub const CHARACTER_GUI_BUILD_SLOT: u32 = 1;
/// CharacterCustomizationMenu's `update(this)`, the menu's per-frame step that loads the player's customization; the
/// slot discovery reads it from, whose address is `GenderToggleSites::menu_update_slot_rva`.
#[cfg(test)]
pub const CHARACTER_MENU_UPDATE_SLOT: u32 = 9;
/// The byte the update sets once it has loaded the player's customization into the menu.
pub const MENU_LOADED: usize = 0x210;
/// The menu's `shared_ptr` to the gender radio group, which the build stores: its pointer first.
pub const MENU_GENDER_GROUP: usize = 0xa8;
/// The group's `vector<Button*>`, begin then end: Male, then Female, as the build hands them over.
pub const GROUP_BUTTONS: usize = 0x8;

#[derive(Debug, PartialEq, Eq)]
pub struct GenderToggleSites {
    /// CharacterCustomizationMenu's update slot, which the hook takes.
    pub menu_update_slot_rva: u32,
    /// The function the slot holds, which the hook calls first.
    pub menu_update: Site,
    /// The group's `select(this, Button*)`.
    pub group_select: Site,
}

impl GenderToggleSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 2] {
        [
            ("character menu update", &self.menu_update),
            ("gender group select", &self.group_select),
        ]
    }
}
