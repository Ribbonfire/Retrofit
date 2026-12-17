//! Reads the sides an author typed in a size window's two boxes, within the window's limits.

use std::ffi::{CString, c_void};

use super::CaptionFn;
use crate::hooks::mygui::ustring;

/// The longest box text read, in UTF-16 units; longer text is not a side (a side has at most three digits, with
/// optional spaces around them).
const MOST_UNITS: usize = 16;

/// A window's side limits: 1 to `most`, and the default each box holds when the window opens, also used for a box
/// with no number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub most: i32,
    pub default: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Side {
    pub cells: i32,
    pub read: Read,
}

/// How a box's text became its side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    Number,
    /// A number outside the limits, clamped to the nearer one.
    Clamped(Past),
    /// No number: the default side.
    NotANumber,
    /// Capped at the most the game's own drawing can hold, because big maps are off for the run (the kill switch).
    Capped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sides {
    pub width: Side,
    pub height: Side,
}

/// Which limit a typed side went past. Create then makes nothing, and the note names that limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Past {
    Most,
    Least,
}

/// Why Create makes nothing of the sides it read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Past(Past),
    /// Two different sides within the limits. Sides are typed by hand but only squares are made, like the game's own
    /// sizes, since the game's terrain script and its tile loader mishandle a world or tile that is not square.
    Unequal,
}

impl Limits {
    /// The side for a box that holds no number.
    pub fn default_side(self) -> Side {
        Side {
            cells: self.default,
            read: Read::NotANumber,
        }
    }

    /// The side a box's text gives: digits, optionally with a leading minus and surrounding spaces, clamped to
    /// 1..most; anything else gives the default.
    pub fn parse(self, units: &[u16]) -> Side {
        let text = String::from_utf16_lossy(units);
        let number = text.trim_matches(' ');
        let (negative, digits) = match number.strip_prefix('-') {
            Some(digits) => (true, digits),
            None => (false, number),
        };
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return self.default_side();
        }
        let size = digits.parse::<i64>().unwrap_or(i64::MAX);
        let cells = if negative { -size } else { size };
        let most = i64::from(self.most);
        let read = if cells > most {
            Read::Clamped(Past::Most)
        } else if cells < 1 {
            Read::Clamped(Past::Least)
        } else {
            Read::Number
        };
        Side {
            cells: cells.clamp(1, most) as i32,
            read,
        }
    }
}

impl Sides {
    pub fn both(side: Side) -> Self {
        Self {
            width: side,
            height: side,
        }
    }

    /// The limit a side went past, the upper one first: a side over it is most likely the one the author meant.
    pub fn past(self) -> Option<Past> {
        let past = |side: Side| match side.read {
            Read::Clamped(past) => Some(past),
            _ => None,
        };
        match (past(self.width), past(self.height)) {
            (Some(Past::Most), _) | (_, Some(Past::Most)) => Some(Past::Most),
            (width, height) => width.or(height),
        }
    }

    /// Why Create makes nothing of these sides: first a side outside the limits, since its box now holds the limit,
    /// then two different sides. `None` for a square within the limits.
    pub fn refusal(self) -> Option<Refusal> {
        match self.past() {
            Some(past) => Some(Refusal::Past(past)),
            None if self.width.cells != self.height.cells => Some(Refusal::Unequal),
            None => None,
        }
    }

    pub fn text(cells: i32) -> CString {
        CString::new(cells.to_string()).unwrap_or_default()
    }

    pub fn at_most(self, cells: i32) -> Self {
        let cap = |side: Side| {
            if side.cells > cells {
                Side {
                    cells,
                    read: Read::Capped,
                }
            } else {
                side
            }
        };
        Self {
            width: cap(self.width),
            height: cap(self.height),
        }
    }

    /// The suffix for the log line about the sides: each side not used as typed, and why. `most` is the window's
    /// limit.
    pub fn notes(self, most: i32) -> String {
        let mut notes = String::new();
        for (name, side) in [("width", self.width), ("height", self.height)] {
            match side.read {
                Read::Number => {}
                Read::Clamped(_) => notes.push_str(&format!(
                    "; the {name} was past 1..{most}, so {}",
                    side.cells
                )),
                Read::NotANumber => {
                    notes.push_str(&format!("; the {name} was no number, so {}", side.cells))
                }
                Read::Capped => notes.push_str(&format!(
                    "; the {name} kept to {}, as big maps are off for this run",
                    side.cells
                )),
            }
        }
        notes
    }
}
/// The side in `edit_box`'s text, inside `limits`.
///
/// # Safety
/// `edit_box` is a live EditBox, `caption` its getCaption; on the main thread.
pub unsafe fn read(caption: CaptionFn, edit_box: *mut c_void, limits: Limits) -> Side {
    // SAFETY: the caller's contract.
    unsafe { typed(caption, edit_box) }
        .map_or_else(|| limits.default_side(), |units| limits.parse(&units))
}

/// The UTF-16 units of `edit_box`'s text as typed, or `None` for text that `ustring::units` does not read.
///
/// # Safety
/// As for `read`.
pub unsafe fn typed(caption: CaptionFn, edit_box: *mut c_void) -> Option<Vec<u16>> {
    // SAFETY: the caller's contract; getCaption returns the box's own UString, which stays valid while nothing else
    // runs.
    let text = unsafe { caption(edit_box) };
    // SAFETY: as above.
    unsafe { ustring::units(text, MOST_UNITS) }
}

#[cfg(test)]
mod tests;
