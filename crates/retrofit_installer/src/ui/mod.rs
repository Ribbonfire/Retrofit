//! The setup's window, styled after the game's Options screen.
//!
//! The setup paints the dialog itself but backs everything a player reads or presses with a real control, so the
//! keyboard and screen readers work as in any Windows dialog.

mod controls;
mod dialog;
mod icon;
mod layout;
mod paint;
mod scene;
mod shapes;
mod theme;
mod wrap;

pub use dialog::{Events, Waker, close, enable, fail, hold, panic_message, progress, run, show};

use crate::pages::{Page, Working};

/// What the window shows: a page, or the steps of the running action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    Page(Page),
    Working(Working),
}

impl Screen {
    /// Returns the screen as plain text, for Ctrl+C.
    pub fn text(&self) -> String {
        match self {
            Self::Page(page) => page.text(),
            Self::Working(working) => working.text(),
        }
    }
}
