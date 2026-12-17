//! The editor's New World window: where it makes its size buttons and where their click creates the world.
//!
//! The window's constructor makes eight buttons, 2 x 2 to 32 x 32, all through one maker (`size_row`). A click hides
//! the window and calls NewWorld with the button's size, either directly or from the "unsaved changes" prompt's Yes.
//! NewWorld resets the editor's world to a square of that size around the origin and stores its bounds in the editor.

use crate::game::build::{Site, SizeRowSites};

#[derive(Debug, PartialEq, Eq)]
pub struct NewWorldSites {
    /// The constructor's `call` of the maker for its last button, "32 x 32". Retargeted so the row of side sizes and
    /// the Create button come after it.
    pub last_button_call: Site,
    /// `Widget* MakeButton(Rows*, const char* label, int size)`: adds a button one row below the last, whose click
    /// creates a world of `size` cells per side.
    pub make_button: Site,
    /// The click's `call NewWorld` and the prompt Yes's, both retargeted.
    pub click_call: Site,
    pub prompt_call: Site,
    /// `void NewWorld(editor, int size)`.
    pub new_world: Site,
    /// `void ResetWorld(world, IntVector2 least, IntVector2 past)`, which NewWorld calls with the editor's world.
    pub reset_world: Site,
    /// `mov [rbx + EDITOR_WINDOW], rax`, where the editor's window build stores the window it made (as it stores the
    /// World Browser at `editor_play::editor::BROWSER`). Its digest pins the offset.
    pub window_store: Site,
    /// What the row of side sizes is made and read with.
    pub row: SizeRowSites,
}

impl NewWorldSites {
    #[cfg(test)]
    pub fn none() -> Self {
        let site = || Site {
            rva: 0,
            bytes: Vec::new(),
        };
        Self {
            last_button_call: site(),
            make_button: site(),
            click_call: site(),
            prompt_call: site(),
            new_world: site(),
            reset_world: site(),
            window_store: site(),
            row: SizeRowSites::none(),
        }
    }

    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> Vec<(&'static str, &Site)> {
        let [grow, client, caption, colour] = self.row.sites();
        vec![
            ("new world last button call", &self.last_button_call),
            ("new world button", &self.make_button),
            grow,
            client,
            ("new world click call", &self.click_call),
            ("new world prompt call", &self.prompt_call),
            ("new world", &self.new_world),
            ("world reset", &self.reset_world),
            ("new world window store", &self.window_store),
            caption,
            colour,
        ]
    }
}

/// The window: its MyGUI window, a second widget, then the vector of its buttons.
pub mod window {
    pub const WIDGET: usize = 0x0;
    /// A second widget that a click hides along with the window and that showing the window shows too (pinned by
    /// the click's digest).
    pub const SHOWN_WITH: usize = 0x8;
    /// Three pointers: first button, one past the last, end of capacity.
    pub const BUTTONS: usize = 0x10;
}

/// Pointer to the window in the editor instance, which builds the window once.
pub const EDITOR_WINDOW: usize = 0x150;
