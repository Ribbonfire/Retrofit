//! Keeps both boxes on the same side: typing 32 in either box shows 32 in the other on the window's next frame, so
//! Create always reads a square.

use super::Limits;

/// What the boxes held on the last frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub width: Vec<u16>,
    pub height: Vec<u16>,
}

impl Seen {
    pub fn both(text: Vec<u16>) -> Self {
        Self {
            width: text.clone(),
            height: text,
        }
    }

    /// The boxes as the row creates them, each holding the window's default.
    pub fn made(limits: Limits) -> Self {
        Self::both(limits.default.to_string().encode_utf16().collect())
    }
}

/// The box whose text is copied to the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leader {
    Width,
    Height,
}

/// Which box leads when the boxes hold `width` and `height` and held `seen` on the last frame: `None` while they
/// agree, otherwise the one typed in since, or the width when both or neither were.
pub fn leader(seen: &Seen, width: &[u16], height: &[u16]) -> Option<Leader> {
    if width == height {
        None
    } else if width == seen.width.as_slice() && height != seen.height.as_slice() {
        Some(Leader::Height)
    } else {
        Some(Leader::Width)
    }
}

#[cfg(test)]
mod tests;
