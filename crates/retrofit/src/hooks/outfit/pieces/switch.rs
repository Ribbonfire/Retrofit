//! The `community_skins` switch, which every character read consults.

use std::sync::atomic::{AtomicBool, Ordering};

use super::redress;

static SHOWN: AtomicBool = AtomicBool::new(true);

/// Whether a character is read wearing the community skins' pieces, or plain, in the vanilla items under them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skins {
    Shown,
    Plain,
}

/// Sets the switch at startup, before any player is dressed, so nobody is dressed again.
pub fn init_skins(shown: bool) {
    SHOWN.store(shown, Ordering::Relaxed);
}

/// Sets whether characters read from now on wear the community skins' pieces or the vanilla items under them, as the
/// switch moves in game. A change also redresses the players of the world being played at its next tick (`redress`)
/// and the main menu's character at its next frame (`character_menu`).
pub fn show_skins(shown: bool) {
    if SHOWN.swap(shown, Ordering::Relaxed) != shown {
        redress::request();
    }
}

/// The switch as `init_skins` or `show_skins` last set it.
pub fn skins_shown() -> bool {
    SHOWN.load(Ordering::Relaxed)
}

/// `skins_shown` as a `Skins`, for a character being read.
pub fn skins() -> Skins {
    if skins_shown() {
        Skins::Shown
    } else {
        Skins::Plain
    }
}
