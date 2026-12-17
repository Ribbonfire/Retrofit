//! The on/off state of each part of Retrofit (`features::Part`), driven by the switches on the cards of the main
//! menu's MODS panel (`mods_menu`).
//!
//! A part installs its code only while the game starts, so a switch changes what the next start runs with: it writes
//! the part's key to retrofit.ini, and the part shows as waiting for a restart while that differs from what this start
//! read.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::{self, Config};
use crate::features::Part;
use crate::hooks::option_rows::{self, Row};
use crate::hooks::outfit::pieces;

/// Each part's setting as this start read it from the file, indexed by `index`. A launch option or the kill switch may
/// run less than the file says; the restart status compares against the file alone.
static STARTED: [AtomicBool; Part::ALL.len()] = [const { AtomicBool::new(true) }; Part::ALL.len()];
/// Each part's setting for the next start, as the switches left it.
static WANTED: [AtomicBool; Part::ALL.len()] = [const { AtomicBool::new(true) }; Part::ALL.len()];
/// The ini the switches save to.
static INI: OnceLock<PathBuf> = OnceLock::new();

/// Where a part stands, for its card's status line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    On,
    Off,
    /// Running now; off from the next start.
    OffAfterRestart,
    /// Off now; on from the next start.
    OnAfterRestart,
}

/// Records what this start runs with from `config`, and the ini the switches save to. Called once at startup, before
/// any switch is used; later calls are ignored.
pub fn begin(config: &Config, ini: PathBuf) {
    if INI.set(ini).is_err() {
        return;
    }
    for part in Part::ALL {
        let on = config.part_on(part);
        STARTED[index(part)].store(on, Ordering::Relaxed);
        WANTED[index(part)].store(on, Ordering::Relaxed);
    }
}

/// Whether `part` is set on for the next start.
fn is_on(part: Part) -> bool {
    WANTED[index(part)].load(Ordering::Relaxed)
}

/// Sets `part` on or off for the next start, without saving it.
fn set(part: Part, on: bool) {
    WANTED[index(part)].store(on, Ordering::Relaxed);
}

/// Writes `part`'s current setting to the ini, off the caller's thread.
fn save(part: Part) {
    let Some(ini) = INI.get() else {
        return;
    };
    save_in(ini, part);
}

/// Whether the community skins are shown (`community_skins`), for the Outfit card on the MODS panel.
pub fn skins_shown() -> bool {
    pieces::skins_shown()
}

/// Shows or hides the community skins on every character from now on and saves the choice; called on a click in the
/// Outfit card. Unlike a part, this takes effect without a restart (`pieces::show_skins`).
pub fn show_skins(shown: bool) {
    if pieces::skins_shown() == shown {
        return;
    }
    pieces::show_skins(shown);
    let Some(ini) = INI.get() else {
        return;
    };
    save_skins(Row::SkinsCard, ini);
}

/// Saves the community skins setting to `ini`, reading it when the save runs rather than now; `row` is where it was
/// clicked.
pub fn save_skins(row: Row, ini: &Path) {
    let ini = ini.to_path_buf();
    option_rows::save(row, move || store_skins(row, &ini));
}

/// The write behind `save_skins`; returns the log line for it.
pub(super) fn store_skins(row: Row, ini: &Path) -> String {
    let shown = pieces::skins_shown();
    let saved = config::store_community_skins(ini, shown);
    option_rows::saved_line(row, if shown { "on" } else { "off" }, saved)
}

/// Handles a click on a part's switch: sets `part` and saves it if the setting changed.
pub fn switch(part: Part, on: bool) {
    if is_on(part) != on {
        set(part, on);
        save(part);
    }
}

/// Where `part` stands: what this start runs with against what the next start will run with.
pub fn status(part: Part) -> Status {
    let started = STARTED[index(part)].load(Ordering::Relaxed);
    match (started, is_on(part)) {
        (true, true) => Status::On,
        (false, false) => Status::Off,
        (true, false) => Status::OffAfterRestart,
        (false, true) => Status::OnAfterRestart,
    }
}

/// Resets to the ini's defaults: every part on, each change saved.
pub fn all_on() {
    for part in Part::ALL {
        switch(part, true);
    }
}

const fn index(part: Part) -> usize {
    part as usize
}

fn save_in(ini: &Path, part: Part) {
    let ini = ini.to_path_buf();
    let row = Row::Part(part);
    option_rows::save(row, move || {
        let on = is_on(part);
        let saved = config::store_part(&ini, part, on);
        option_rows::saved_line(row, if on { "on" } else { "off" }, saved)
    });
}

#[cfg(test)]
mod tests;
