//! The text of the readout's box.
//!
//! The text goes through `setCaptionWithReplacing`, which replaces the game's language tags (`#{...}`) with the words
//! in the player's language and reads any other `#` as the start of a colour. So `#` appears only where it starts a
//! MyGUI colour tag (`status`) or a language tag. The text is ASCII except for the speed-up's words in the game's
//! language (`speed_up_text`).

use std::ffi::{CStr, CString};

use super::levels::Levels;
use super::meter::Reading;
use super::status::{INK_TAG, Status, whole};

/// The game's tag for "Physics Quality", as its options page shows it.
const QUALITY_TAG: &str = "#{MENU_OPTIONS_GAMEPLAY_PHYSICS_QUALITY}";

/// What Detailed adds to a reading.
#[derive(Debug, PartialEq)]
pub struct Detail {
    /// The frame rate of the slowest frames (`Meter::low_fps`); `None` before any frame is counted.
    pub low_fps: Option<f64>,
    /// The physics levels the worlds run at; empty while no world has physics, or when the level is not read.
    pub levels: Levels,
    /// The physics speed-up's state in the game's language (`speed_up_text::in_readout`); `None` while the MODS
    /// panel's card has it out.
    pub speed_up: Option<String>,
}

/// Simple's line for `reading`: frames, then the game's ticks per second, the ticks in yellow while the game falls
/// behind and in red when it falls far behind (`Status::of_ticks`). With `detail`, Detailed's lines follow: frame times
/// and the 1 % low, then the physics level if one was read, then the physics speed-up's state on a line of its own (On,
/// Partial with its reason, or Off; the last two in the warning colour, see `speed_up_text::in_readout`), unless the
/// MODS panel's card has it out.
pub fn line(reading: &Reading, detail: Option<&Detail>) -> CString {
    let frames = whole(reading.frames_per_second);
    let ticks = whole(reading.ticks_per_second);
    let mut text = format!(
        "{frames} FPS   {}",
        coloured(&format!("{ticks} TPS"), Status::of_ticks(ticks))
    );
    if let Some(detail) = detail {
        text.push_str(&format!(
            "\n{:.1} ms ({:.1}-{:.1})",
            reading.mean_ms, reading.shortest_ms, reading.longest_ms
        ));
        if let Some(low) = detail.low_fps {
            text.push_str(&format!("   1% low {} FPS", whole(low)));
        }
        if let Some(levels) = levels_said(detail.levels) {
            text.push_str(&format!("\n{QUALITY_TAG}: {levels}"));
        }
        if let Some(said) = &detail.speed_up {
            text.push_str(&format!("\n{said}{INK_TAG}"));
        }
    }
    CString::new(text).expect("numbers, words and tags hold no NUL")
}

/// The game's names for each of `levels` as language tags, lowest first; `None` for an empty set.
pub fn levels_said(levels: Levels) -> Option<String> {
    let said: Vec<String> = levels.each().map(level_tag).collect();
    (!said.is_empty()).then(|| said.join(" / "))
}

/// The number of lines in `line`.
pub fn line_count(line: &CStr) -> usize {
    line.to_bytes()
        .iter()
        .filter(|&&byte| byte == b'\n')
        .count()
        + 1
}

// The game's name for `level`: 8 Advanced, 9 Smart, 10 Smart (Fast), 11 Advanced (Fast) (the game tick drops 8 to 9
// and 11 to 10), and 0..7 for Simple 1..8. These are the values the Gameplay page gives its items (1.1.0.915 at
// 0x31aeec: 7 before SIMPLE8, down to 1 before SIMPLE2).
fn level_tag(level: u32) -> String {
    let named = match level {
        8 => "ADVANCED",
        9 => "SMART",
        10 => "SMART_FAST",
        11 => "ADVANCED_FAST",
        simple => return format!("#{{MENU_OPTIONS_GAMEPLAY_PHYSICS_SIMPLE{}}}", simple + 1),
    };
    format!("#{{MENU_OPTIONS_GAMEPLAY_PHYSICS_{named}}}")
}

// `part` in `status`'s colour, followed by the box's white so nothing after it picks up the colour.
fn coloured(part: &str, status: Status) -> String {
    match status.tag() {
        Some(tag) => format!("{tag}{part}{INK_TAG}"),
        None => part.to_owned(),
    }
}

#[cfg(test)]
mod tests;
