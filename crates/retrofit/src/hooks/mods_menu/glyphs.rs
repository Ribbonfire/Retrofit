//! Makes sure the panel's text renders without missing-glyph boxes.
//!
//! The game's English fonts cover Latin (Shentox), and some also Cyrillic and Greek (Inter), but a Workshop title or a
//! player name may contain any character, and MyGUI draws a box for a glyph the font lacks. Text the requested font
//! cannot fully draw gets stand-ins for the missing characters (`fold`). It stays in the requested font if that covers
//! the rest; otherwise it moves to the closest-sized game font that does, as long as that font is not much larger. A
//! character no font has is dropped. A word that loses all its letters, or a text with nothing visible left, becomes
//! "?".

mod cmap;
mod fold;
mod source;

use std::ffi::{CStr, CString};

use self::cmap::Coverage;
use self::fold::Fold;
#[cfg(test)]
pub use self::source::whole_fonts;
pub use self::source::{fit, refresh};

/// The largest size of a fallback font relative to the requested one; a larger font would overflow its row.
const MOST_LARGER: f32 = 1.5;

/// One of the game's fully rasterized fonts: its resource name, its size, and the index of its file's entry in
/// `Glyphs::coverages`.
#[derive(Debug, PartialEq)]
struct Font {
    name: CString,
    size: f32,
    coverage: usize,
}

/// The fully rasterized fonts of the game's current language, and the characters their files cover.
#[derive(Debug, Default, PartialEq)]
pub struct Glyphs {
    fonts: Vec<Font>,
    coverages: Vec<Coverage>,
}

/// How to write a text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fitted {
    /// The text to write, if it differs from the requested one.
    pub text: Option<String>,
    /// The font to use, if it differs from the requested one.
    pub font: Option<CString>,
}

impl Glyphs {
    /// Fits `text` to `wanted` or to the nearby font that draws the most of it. Returns no change when `wanted` draws
    /// all of it or is not one of these fonts.
    pub fn fit(&self, text: &str, wanted: &CStr) -> Fitted {
        let Some(first) = self
            .fonts
            .iter()
            .find(|font| font.name.as_c_str() == wanted)
        else {
            return Fitted::default();
        };
        if text.chars().all(|ch| self.draws(first, ch)) {
            return Fitted::default();
        }
        let mut others: Vec<&Font> = self
            .fonts
            .iter()
            .filter(|font| !std::ptr::eq(*font, first) && font.size <= first.size * MOST_LARGER)
            .collect();
        // Closest in size first; on a tie the smaller one, so it fits the space meant for `wanted`.
        others.sort_by(|a, b| {
            let apart = |font: &Font| (font.size - first.size).abs();
            apart(a)
                .total_cmp(&apart(b))
                .then(a.size.total_cmp(&b.size))
        });
        let mut best = (first, self.written(text, first));
        for font in others {
            if best.1.lost == 0 {
                break;
            }
            let written = self.written(text, font);
            if written.lost < best.1.lost {
                best = (font, written);
            }
        }
        let (font, written) = best;
        Fitted {
            text: Some(written.tidy(text)),
            font: (!std::ptr::eq(font, first)).then(|| font.name.clone()),
        }
    }

    fn draws(&self, font: &Font, ch: char) -> bool {
        // MyGUI handles whitespace itself; no font needs a glyph for these.
        matches!(ch, ' ' | '\n' | '\r' | '\t')
            || self
                .coverages
                .get(font.coverage)
                .is_some_and(|coverage| coverage.draws(ch))
    }

    /// `text` with a stand-in for each character `font` lacks and "?" for a word that lost all its letters, along with
    /// the number of characters lost.
    fn written(&self, text: &str, font: &Font) -> Written {
        let small_capitals_folded = text
            .chars()
            .any(|ch| !self.draws(font, ch) && matches!(fold::fold(ch), Fold::SmallCapital(_)));
        let mut written = Written {
            text: String::with_capacity(text.len()),
            lost: 0,
        };
        // Where the current word starts in the output, and whether it has lost a letter.
        let (mut word, mut lost_letter) = (0, false);
        for ch in text.chars().chain([' ']) {
            let ends_word = ch.is_whitespace();
            if ends_word && lost_letter && written.text.len() == word {
                written.text.push('?');
            }
            let drawn = self.draws(font, ch);
            match fold::fold(ch) {
                Fold::SmallCapital(capital)
                    if small_capitals_folded && self.draws(font, capital) =>
                {
                    written.text.push(capital);
                }
                _ if drawn => written.text.push(ch),
                Fold::Char(to) if self.draws(font, to) => written.text.push(to),
                Fold::Text(to) if to.chars().all(|ch| self.draws(font, ch)) => {
                    written.text.push_str(to);
                }
                Fold::Invisible => {}
                _ => {
                    written.lost += 1;
                    lost_letter |= ch.is_alphabetic();
                }
            }
            if ends_word {
                (word, lost_letter) = (written.text.len(), false);
            }
        }
        // Drop the sentinel space appended to end the last word.
        written.text.pop();
        written
    }
}

struct Written {
    text: String,
    lost: usize,
}

impl Written {
    /// Closes the gaps left by lost characters, or returns "?" when nothing visible of `from` is left.
    fn tidy(self, from: &str) -> String {
        if self.lost == 0 {
            return self.text;
        }
        let mut tidy = String::with_capacity(self.text.len());
        for ch in self.text.chars() {
            if ch == ' ' && (tidy.is_empty() || tidy.ends_with([' ', '\n'])) {
                continue;
            }
            if ch == '\n' && tidy.ends_with(' ') {
                tidy.pop();
            }
            tidy.push(ch);
        }
        if tidy.ends_with(' ') {
            tidy.pop();
        }
        if tidy.trim().is_empty() && !from.trim().is_empty() {
            return "?".to_owned();
        }
        tidy
    }
}

#[cfg(test)]
mod tests;
