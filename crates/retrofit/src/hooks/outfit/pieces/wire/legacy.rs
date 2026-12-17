//! Retrofit 0.5.8's tags: a whole colour word, where later versions write a half.

use super::super::outfit;
use super::super::slots::{Character, SLOTS, colour, set_colour, set_mark};
use super::super::table::{Table, Tag};
use super::codec;

/// "VSC" in the high three bytes, the piece's tag number in the low one.
pub const TAG: u32 = 0x5653_4300;
pub const FACE: usize = 0;
pub const HAIR: usize = 1;
pub const FACIAL_HAIR: usize = 2;

/// Whether any of `character`'s words is one of Retrofit 0.5.8's tags.
pub fn names_the_outfit(character: &Character) -> bool {
    (FACIAL_HAIR..SLOTS).any(|word| {
        let number = colour(character, word) ^ TAG;
        number < u32::from(outfit::PIECES)
    })
}

/// Turns each of Retrofit 0.5.8's whole-word tags into the piece's tag half. Every such word is cleared before any half
/// is written, since a half can land in another piece's old word (the Hat's half lies in the Boots' word). No half the
/// current format writes matches `TAG`'s high half, so a character in halves is never mistaken for an old one. A block
/// could be, so the caller does not upgrade blocks.
pub fn upgrade_tags(table: &Table, character: &mut Character) {
    let legacy: Vec<(usize, usize, u16)> = (table.pieces.iter())
        .filter_map(|piece| {
            let Tag::Outfit(number) = piece.tag else {
                return None;
            };
            let word = word_of(piece.category)?;
            (colour(character, word) == TAG | u32::from(number)).then_some((
                word,
                piece.category,
                number,
            ))
        })
        .collect();
    for &(word, _, _) in &legacy {
        set_colour(character, word, 0);
    }
    for &(_, category, number) in &legacy {
        set_mark(character, category, codec::tag(number));
    }
}

/// The word Retrofit 0.5.8 tagged `category`'s piece in: the category's own, except the Hair's, which went in the
/// Facial Hair's word, and the Face's, which had none because its word is the skin colour.
pub fn word_of(category: usize) -> Option<usize> {
    match category {
        FACE => None,
        HAIR => Some(FACIAL_HAIR),
        _ => Some(category),
    }
}
