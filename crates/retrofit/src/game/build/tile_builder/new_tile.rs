//! The Tile Builder's New Tile window.
//!
//! Its list builder makes five buttons, Small, Medium, Large, XL and XXL, for 1, 2, 4, 8 and 16 cells per side, all
//! through one maker (`size_row`). A button's click is a std::function holding the window and the size: it calls the
//! editor's new-tile request with the triple {size, size, 0}, then hides the window and a second widget. The request
//! either asks about unsaved changes, keeping the triple for later, or creates the tile right away. The tile stores
//! the triple's x and y as its cell counts, so nothing in the data requires a tile to be square.

use crate::game::build::{Site, SizeRowSites};

#[derive(Debug, PartialEq, Eq)]
pub struct NewTileSites {
    /// The list builder's `call`s of the maker for its first four buttons. Retargeted so they are labelled by size.
    pub button_calls: [Site; 4],
    /// Its call for the last button, XXL. Retargeted so the row of side sizes and the Create button come after it.
    pub last_button_call: Site,
    /// `Widget* MakeButton(Rows*, const char* label, int size)`, the twin of New World's.
    pub make_button: Site,
    /// The click's `call` of the request, retargeted.
    pub click_call: Site,
    /// `void RequestNewTile(TileEditor*, const int (*size)[3])`.
    pub request: Site,
    /// `Widget* (Widget*)`, a getter the click calls on the window's widget to find the second widget it hides.
    pub shown_with: Site,
    /// `mov [r14 + GUI_WINDOW], rax`, where the TileEditor's GUI build stores the window it made. Its digest pins the
    /// offset.
    pub window_store: Site,
    /// What the row of side sizes is made and read with.
    pub row: SizeRowSites,
}

impl NewTileSites {
    /// Every site of its own, named as a test reports it. The row's sites are listed with New World's.
    #[cfg(test)]
    pub fn sites(&self) -> Vec<(&'static str, &Site)> {
        let [first, second, third, fourth] = &self.button_calls;
        vec![
            ("new tile first button call", first),
            ("new tile second button call", second),
            ("new tile third button call", third),
            ("new tile fourth button call", fourth),
            ("new tile last button call", &self.last_button_call),
            ("new tile button", &self.make_button),
            ("new tile click call", &self.click_call),
            ("new tile request", &self.request),
            ("new tile shown with", &self.shown_with),
            ("new tile window store", &self.window_store),
        ]
    }
}

/// Pointer to the window in the TileEditor's GUI (`tile_editor::GUI`), which builds the window once.
pub const GUI_WINDOW: usize = 0x30;

/// The window: its MyGUI window, then the vector of its buttons.
pub mod window {
    pub const WIDGET: usize = 0x0;
    /// Three pointers: first button, one past the last, end of capacity.
    pub const BUTTONS: usize = 0x8;
}
