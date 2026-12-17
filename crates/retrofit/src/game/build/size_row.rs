//! What the editors' size windows share. The World Builder's New World and the Tile Builder's New Tile windows make
//! their buttons through makers of the same shape: each adds an "EditorButton" one row below the last in the window's
//! client and counts the rows, and the window's height follows the final count. Retrofit's row of side boxes and
//! Create goes below them, made with MyGUI's own widgets.

use crate::game::build::{MyGuiSites, Site};

#[derive(Debug, PartialEq, Eq)]
pub struct SizeRowSites {
    /// `Widget** std::vector<Widget*>::_Emplace_reallocate(vector*, Widget** at, Widget* const* value)`: a window's
    /// push of a button into a full vector.
    pub grow_buttons: Site,
    /// `Widget* Widget::getClientWidget(this)`: where the makers put their buttons.
    pub client: Site,
    /// EditBox's vtable, which a widget made as an "EditBox" must have, and its getCaption.
    pub edit_box_vtable_rva: u32,
    pub edit_caption: Site,
    /// Widget's vtable and `Widget::setColour(this, const Colour&)`: the boxes' fills, in the game's button grey.
    pub widget_vtable_rva: u32,
    pub set_colour: Site,
    /// MyGUI's functions the row's boxes are made and read with.
    pub mygui: MyGuiSites,
}

impl SizeRowSites {
    #[cfg(test)]
    pub fn none() -> Self {
        let site = || Site {
            rva: 0,
            bytes: Vec::new(),
        };
        Self {
            grow_buttons: site(),
            client: site(),
            edit_box_vtable_rva: 0,
            edit_caption: site(),
            widget_vtable_rva: 0,
            set_colour: site(),
            mygui: MyGuiSites::none(),
        }
    }

    /// Every site of its own (MyGUI's are listed with MyGUI's), named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 4] {
        [
            ("new world buttons grow", &self.grow_buttons),
            ("widget client", &self.client),
            ("EditBox get caption", &self.edit_caption),
            ("widget set colour", &self.set_colour),
        ]
    }
}

/// What a maker takes first: the rows made so far, which it counts on, and the window.
pub mod rows {
    /// `*mut i32`: the rows so far.
    pub const COUNT: usize = 0x0;
    /// `*mut` the window.
    pub const WINDOW: usize = 0x8;
}

/// A row's place in the window's client, as the makers lay their buttons out: the row's top is
/// `ROW_TOP + row * ROW_STEP`.
pub const ROW_LEFT: i32 = 20;
pub const ROW_TOP: i32 = 20;
pub const ROW_STEP: i32 = 50;
pub const ROW_WIDTH: i32 = 160;
pub const ROW_HEIGHT: i32 = 40;
/// The makers' MyGUI align for their buttons: left and top.
pub const ROW_ALIGN: u32 = 10;

/// MyGUI's TextBox::getCaption slot, which EditBox overrides with its own text.
#[cfg(test)]
pub const EDIT_BOX_GET_CAPTION_SLOT: u32 = 18;
