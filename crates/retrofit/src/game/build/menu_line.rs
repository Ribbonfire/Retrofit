//! Retrofit's line in the main menu: a TextBox added to the game's own footer, one line above the game's version line,
//! made and written through the exe's MyGUI (`MyGuiSites`) from the main menu's update.
//!
//! The line reaches the footer from the menu, along the game's own build: MainMenuRootGui's root at `MENU_ROOT_OFFSET`
//! (its build, vf1, stores it there, then loads the footer's layout under it), the footer's panel and the game's
//! version line by their layout names under it. It reads the version line's place at `WIDGET_COORD_OFFSET`, never
//! writes it.

use super::Site;
use super::mygui::MyGuiSites;

/// GuiBase's `(this, const std::string& name)`, which MainMenuRootGui keeps: it finds the widget of that name under the
/// GUI's root with MyGUI's findWidget, `mov rcx, [rbx + 8]` before the call. Its digest pins the root's offset; the
/// menu's build, which stores the root, writes the build's number into the version line, so its body differs in every
/// build.
#[cfg(test)]
pub const MAIN_MENU_ROOT_FIND_SLOT: u32 = 6;
/// `TextBox::getTextRegion(this, IntCoord* out) -> out`, the slot before `getTextSize`: it reads a widget's IntCoord.
#[cfg(test)]
pub const TEXTBOX_TEXT_REGION_SLOT: u32 = 15;

/// In the MainMenuRootGui, the root widget it made ("MainMenu", on layer Back): its build's `mov [rsi + 8], rax` right
/// after the root's creation, read by GuiBase's find.
pub const MENU_ROOT_OFFSET: usize = 0x8;
/// In a MyGUI widget, its ICroppedRectangle base: `Widget::setCoord(int x4)`'s `add rcx, 8` before it calls that
/// base's setCoord.
pub const WIDGET_RECTANGLE_OFFSET: usize = 0x8;
/// In an ICroppedRectangle, its place under its parent, `IntCoord {left, top, width, height}`:
/// `TextBox::getTextRegion` reads its text sub-widget's there.
pub const RECTANGLE_COORD_OFFSET: usize = 0x18;
/// In a MyGUI widget, its place under its parent: the line reads the game's version line's there, and checks the offset
/// on itself once it is made, where it must read back the place it was made at.
pub const WIDGET_COORD_OFFSET: usize = WIDGET_RECTANGLE_OFFSET + RECTANGLE_COORD_OFFSET;

#[derive(Debug, PartialEq, Eq)]
pub struct MenuLineSites {
    /// MainMenuRootGui's update slot and the function it holds, which the line's update follows (`hooks::main_menu`).
    pub menu_update_slot_rva: u32,
    pub menu_update: Site,
    /// Widget's vtable, which the menu's root and the footer's panel must have.
    pub widget_vtable_rva: u32,
    /// `Widget::setCoord(this, left, top, width, height)`, which places the line once it is made.
    pub set_coord: Site,
    /// What the line, the footer's panel and the game's version line are found, made and written with.
    pub mygui: MyGuiSites,
}

impl MenuLineSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 2] {
        [
            ("main menu update", &self.menu_update),
            ("widget set coord", &self.set_coord),
        ]
    }
}
