//! The MODS button in the main menu and the panel it opens: a MyGUI Button in the menu's button panel, in EXIT GAME's
//! place with EXIT GAME moved one step down, and a panel down the right side of the view. Both are made through the
//! exe's MyGUI (`MyGuiSites`) from the main menu's update, like the menu line (`menu_line`), and found along the same
//! root.
//!
//! A click on one of Retrofit's buttons is read from the button itself: MyGUI calls its WidgetInput base's
//! `onMouseButtonClick` slot before it raises the click event, and `hooks::mygui::clicks` points that slot of our
//! buttons at our own recorder. Button's WidgetInput vtable has 16 slots, and the click slot (8) holds WidgetInput's
//! empty `ret 0`, which `hooks::mygui::clicks` checks before it replaces the slot.

use super::Site;
use super::mygui::MyGuiSites;

/// In a WidgetInput vtable, `onMouseButtonClick()`: MyGUI 3.4.2's `_riseMouseButtonClick` calls it, then the event.
pub const CLICK_SLOT: usize = 8;
/// `onMouseWheel(int)`: `_riseMouseWheel` calls it on the widget under the mouse, then the event. Empty in WidgetInput
/// and not overridden by Button, like the click slot: slots 3 to 5 hold the same `ret 0`.
pub const WHEEL_SLOT: usize = 5;
/// `onMouseDrag(int, int, MouseButton)`, called as the mouse moves with a button held since it went down on the widget,
/// and `onMouseMove(int, int)`, called as it moves over the widget otherwise, both with the mouse's place in the view.
/// Empty in WidgetInput and not overridden by Button.
pub const DRAG_SLOT: usize = 3;
pub const MOVE_SLOT: usize = 4;
/// `onMouseLostFocus(Widget*)` and `onMouseSetFocus(Widget*)`: MyGUI calls them as the mouse leaves a widget and comes
/// onto it. Button overrides both to light itself, then calls WidgetInput's. Button's slots 1 and 2 hold
/// `_setMouseFocus(false)` and `_setMouseFocus(true)`, and Widget's hold WidgetInput's empty `ret 0`.
pub const LOST_FOCUS_SLOT: usize = 1;
pub const SET_FOCUS_SLOT: usize = 2;
/// The slots of a WidgetInput vtable, the last `onKeyChangeRootFocus(bool)`.
pub const INPUT_SLOTS: usize = 16;

#[derive(Debug, PartialEq, Eq)]
pub struct ModsMenuSites {
    /// MainMenuRootGui's update slot and the function it holds, which the button's update follows
    /// (`hooks::main_menu`).
    pub menu_update_slot_rva: u32,
    pub menu_update: Site,
    /// The vtables a widget made as a "Widget", a "Button" or an "ImageBox" must have; Widget's is also the menu
    /// root's and the button panel's.
    pub widget_vtable_rva: u32,
    pub button_vtable_rva: u32,
    pub image_box_vtable_rva: u32,
    /// The vtable a widget made as an "EditBox" must have (the search), and `EditBox::getCaption(this)`, which reads
    /// what is typed in it.
    pub edit_box_vtable_rva: u32,
    pub edit_caption: Site,
    /// `Widget::setCoord(this, left, top, width, height)`: the panel grows, EXIT GAME moves down.
    pub set_coord: Site,
    /// `Widget::setColour(this, const Colour&)`: the panel's tint.
    pub set_colour: Site,
    /// `Widget::setAlpha(this, float)`: the dimmer behind the panel, faded in as the panel slides in.
    pub set_alpha: Site,
    /// `ImageBox::setImageTexture(this, const std::string&)`: the button's icon.
    pub set_image_texture: Site,
    /// `Widget::baseCreateWidget(this, style, type, skin, coord, align, layer, name, template)`, which createWidgetT
    /// calls with the Child style: the dimmer and the panel are made with the Overlapped one, which gives each its
    /// own node in the menu's layer, drawn after the root's node and the menu's text in it.
    pub base_create: Site,
    pub mygui: MyGuiSites,
}

impl ModsMenuSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 7] {
        [
            ("main menu update", &self.menu_update),
            ("widget set coord", &self.set_coord),
            ("widget set colour", &self.set_colour),
            ("widget set alpha", &self.set_alpha),
            ("ImageBox set texture", &self.set_image_texture),
            ("EditBox get caption", &self.edit_caption),
            ("widget base create", &self.base_create),
        ]
    }
}
