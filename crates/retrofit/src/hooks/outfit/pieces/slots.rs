//! The customization as the serializer reads it and the character menu edits it (`build::character`): one uuid per
//! slot, one slot per category, and one colour word per slot. The game reads only two of the colours, the Face's (the
//! skin) and the Hair's (which the facial hair shares).
//!
//! The words the game never reads carry the pieces' marks, one 16-bit half per slot from word 2 on, slot 0 first: a
//! tag on the wire (`wire`), or the vanilla pick under a piece in memory (`under`). Nine halves fit in words 2 to 6,
//! so every slot has one whatever category a piece is made for. A character that names a skin is sent with all seven
//! words as one block instead (`wire::block`), and in memory words 7 and 8 carry the number of what it names but does
//! not wear (`wire::held`).

use std::array;

use crate::game::build::character;

pub type Character = [u8; character::SIZE];

/// The customization's slots, one per category.
pub const SLOTS: usize = 9;
/// The first colour word the marks take: the words before it are the colours the game reads.
const FIRST_MARK_WORD: usize = 2;

/// The colour words the game never reads, word 2 onwards.
pub type UnreadWords = [u32; SLOTS - FIRST_MARK_WORD];

pub fn uuid(character: &Character, slot: usize) -> [u8; 16] {
    let at = character::UUIDS + 16 * slot;
    let mut uuid = [0; 16];
    uuid.copy_from_slice(&character[at..at + 16]);
    uuid
}

pub fn set_uuid(character: &mut Character, slot: usize, uuid: [u8; 16]) {
    let at = character::UUIDS + 16 * slot;
    character[at..at + 16].copy_from_slice(&uuid);
}

pub fn colour(character: &Character, slot: usize) -> u32 {
    let at = character::COLOURS + 4 * slot;
    u32::from_le_bytes([
        character[at],
        character[at + 1],
        character[at + 2],
        character[at + 3],
    ])
}

pub fn set_colour(character: &mut Character, slot: usize, value: u32) {
    let at = character::COLOURS + 4 * slot;
    character[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// The mark half of `slot`: the low half of word 2 for slot 0, its high half for slot 1, and so on.
pub fn mark(character: &Character, slot: usize) -> u16 {
    let at = mark_at(slot);
    u16::from_le_bytes([character[at], character[at + 1]])
}

pub fn set_mark(character: &mut Character, slot: usize, value: u16) {
    let at = mark_at(slot);
    character[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

/// Whether the game shows `a` and `b` alike: equal but for the colour words it never reads.
pub fn looks_alike(a: &Character, b: &Character) -> bool {
    let unread = character::COLOURS + 4 * FIRST_MARK_WORD..character::COLOURS + 4 * SLOTS;
    a[..unread.start] == b[..unread.start] && a[unread.end..] == b[unread.end..]
}

fn mark_at(slot: usize) -> usize {
    character::COLOURS + 4 * FIRST_MARK_WORD + 2 * slot
}

pub fn unread_words(character: &Character) -> UnreadWords {
    array::from_fn(|at| colour(character, FIRST_MARK_WORD + at))
}

pub fn set_unread_words(character: &mut Character, words: &UnreadWords) {
    for (word, &value) in (FIRST_MARK_WORD..).zip(words) {
        set_colour(character, word, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_slot_has_a_half_of_its_own_in_a_word_the_game_does_not_read() {
        for slot in 0..SLOTS {
            let mut character = [0; character::SIZE];
            set_mark(&mut character, slot, 0xffff);
            let touched: Vec<usize> = (0..SLOTS)
                .filter(|&word| colour(&character, word) != 0)
                .collect();
            assert_eq!(touched, [FIRST_MARK_WORD + slot / 2], "slot {slot}");
            let half = if slot % 2 == 0 {
                0x0000_ffff
            } else {
                0xffff_0000
            };
            assert_eq!(colour(&character, touched[0]), half, "slot {slot}");
            for other in (0..SLOTS).filter(|&other| other != slot) {
                assert_eq!(mark(&character, other), 0, "slot {slot} over {other}");
            }
            assert_eq!(mark(&character, slot), 0xffff);
        }
    }

    #[test]
    fn the_unread_words_are_the_seven_after_the_two_colours() {
        let mut character = [0xee; character::SIZE];
        let words = [1, 2, 3, 4, 5, 6, 7];
        set_unread_words(&mut character, &words);
        assert_eq!(unread_words(&character), words);
        assert_eq!(colour(&character, 1), 0xeeee_eeee);
        assert_eq!((colour(&character, 2), colour(&character, 8)), (1, 7));
        let first = character::COLOURS + 4 * 2;
        assert_eq!(character[..first], [0xee; character::SIZE][..first]);
        assert!(looks_alike(&character, &[0xee; character::SIZE]));
    }

    #[test]
    fn a_slots_uuid_and_word_are_its_own() {
        let mut character = [0; character::SIZE];
        set_uuid(&mut character, 8, [0xab; 16]);
        set_colour(&mut character, 8, 0x0102_0304);
        assert_eq!(uuid(&character, 8), [0xab; 16]);
        assert_eq!(colour(&character, 8), 0x0102_0304);
        assert_eq!(uuid(&character, 7), [0; 16]);
        assert_eq!(colour(&character, 7), 0);
        assert_eq!(character[character::SIZE - 4..], [4, 3, 2, 1]);
    }
}
