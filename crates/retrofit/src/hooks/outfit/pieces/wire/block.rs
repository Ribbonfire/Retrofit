//! A character's skins on the wire: the 224 bits of the colour words the game never reads, packed as one block.
//!
//! The low three bits are set, which no other form of those words has: in 0.5.9's halves the Face's half is empty, and
//! a 0.5.8 word there ends in 1. Next comes a 7-bit value for each slot but the Face (no skin has a piece for it), then
//! five 33-bit Workshop ids in ascending order. A value is 0, one of the Santa outfit's pieces, a piece given by its
//! item's id and its place in the item, or `MORE`: a piece whose item got no id. The first five items, in slot order,
//! get ids.
//!
//! A game that resets a slot zeroes that slot's word. What is left is read only while it is still a block `pack` would
//! make. Such a block may then name a different item than was sent, which is put on only if it is a skin with a piece
//! for the slot.

use retrofit_skins::limits;

use super::super::outfit;
use super::super::slots::{SLOTS, UnreadWords};
use super::super::table::Tag;
use super::look::{Look, Named};

/// How many skin items a block has ids for.
const IDS: usize = 5;
const MARKER: u64 = 0b111;
const MARKER_BITS: usize = 3;
const VALUE_BITS: usize = 7;
const ID_BITS: usize = 33;
const FIRST_ID: usize = MARKER_BITS + VALUE_BITS * (SLOTS - 1);

const OUTFIT: u64 = 1;
const SKIN: u64 = OUTFIT + outfit::PIECES as u64;
const PLACES: u64 = limits::PIECES as u64;
const MORE: u64 = SKIN + PLACES * IDS as u64;

const _: () = assert!(FIRST_ID + ID_BITS * IDS == 32 * size_of::<UnreadWords>() / 4);
const _: () = assert!(MORE < 1 << VALUE_BITS);

pub fn is_block(words: &UnreadWords) -> bool {
    field(words, 0, MARKER_BITS) == MARKER
}

pub fn pack(look: &Look) -> UnreadWords {
    let mut ids: Vec<u64> = Vec::with_capacity(IDS);
    for item in look[1..].iter().filter_map(|named| Some(skin(*named)?.0)) {
        if ids.len() < IDS && !ids.contains(&item) {
            ids.push(item);
        }
    }
    ids.sort_unstable();
    let mut words = UnreadWords::default();
    set_field(&mut words, 0, MARKER_BITS, MARKER);
    for (slot, named) in look.iter().enumerate().skip(1) {
        let value = match *named {
            None => 0,
            Some(Named::Piece(Tag::Outfit(number))) => OUTFIT + u64::from(number),
            Some(_) => skin(*named)
                .and_then(|(item, place)| {
                    let at = ids.binary_search(&item).ok()?;
                    Some(SKIN + PLACES * at as u64 + place)
                })
                .unwrap_or(MORE),
        };
        set_field(&mut words, value_at(slot), VALUE_BITS, value);
    }
    for (at, &id) in ids.iter().enumerate() {
        set_field(&mut words, FIRST_ID + ID_BITS * at, ID_BITS, id);
    }
    words
}

/// What a block names; `None` for one `pack` does not make.
pub fn unpack(words: &UnreadWords) -> Option<Look> {
    let mut look = [None; SLOTS];
    for (slot, named) in look.iter_mut().enumerate().skip(1) {
        *named = match field(words, value_at(slot), VALUE_BITS) {
            0 => None,
            MORE => Some(Named::More),
            value if value < SKIN => Some(Named::Piece(Tag::Outfit(
                u16::try_from(value - OUTFIT).ok()?,
            ))),
            value => {
                let at = usize::try_from((value - SKIN) / PLACES).ok()?;
                if at >= IDS {
                    return None;
                }
                Some(Named::Piece(Tag::Skin {
                    item: field(words, FIRST_ID + ID_BITS * at, ID_BITS),
                    place: u8::try_from((value - SKIN) % PLACES).ok()?,
                }))
            }
        };
    }
    (pack(&look) == *words).then_some(look)
}

/// The item and place of a skin's piece a block has bits for.
fn skin(named: Option<Named>) -> Option<(u64, u64)> {
    match named {
        Some(Named::Piece(Tag::Skin { item, place })) => {
            let place = u64::from(place);
            ((1..1 << ID_BITS).contains(&item) && place < PLACES).then_some((item, place))
        }
        _ => None,
    }
}

fn value_at(slot: usize) -> usize {
    MARKER_BITS + VALUE_BITS * (slot - 1)
}

fn field(words: &UnreadWords, at: usize, bits: usize) -> u64 {
    (0..bits).fold(0, |value, bit| {
        let place = at + bit;
        value | u64::from(words[place / 32] >> (place % 32) & 1) << bit
    })
}

// Only sets bits: the field must still be 0.
fn set_field(words: &mut UnreadWords, at: usize, bits: usize, value: u64) {
    for bit in (0..bits).filter(|bit| value >> bit & 1 == 1) {
        let place = at + bit;
        words[place / 32] |= 1 << (place % 32);
    }
}

#[cfg(test)]
mod tests {
    use super::super::look::tests::wearing;
    use super::*;

    const LAST_ID: u64 = (1 << ID_BITS) - 1;

    fn piece(item: u64, place: u8) -> Option<Named> {
        Some(Named::Piece(Tag::Skin { item, place }))
    }

    #[test]
    fn the_layout_is_the_one_other_players_read() {
        let mut look = [None; SLOTS];
        look[1] = Some(Named::Piece(Tag::Outfit(1)));
        look[3] = piece(0x1_2345_6789, 2);
        look[8] = piece(7, 15);
        // The marker, 2 for slot 1 and 25 (place 2 of the second id) for slot 3; then 22 for slot 8, the first id (7)
        // and the second id.
        let words = [0x0032_0017, 0x3960_0000, 0x9000_0000, 0x1234_5678, 0, 0, 0];
        assert_eq!(pack(&look), words);
    }

    #[test]
    fn every_value_comes_back() {
        for place in 0..16 {
            for at in 0..IDS {
                let mut look = wearing(&[10, 20, 30, 40, LAST_ID]);
                look[1 + at] = piece([10, 20, 30, 40, LAST_ID][at], place);
                look[6] = Some(Named::More);
                look[7] = Some(Named::Piece(Tag::Outfit(0)));
                look[8] = Some(Named::Piece(Tag::Outfit(5)));
                assert_eq!(unpack(&pack(&look)), Some(look), "{place} of {at}");
            }
        }
    }

    #[test]
    fn items_past_the_first_five_slots_or_past_the_bits_go_as_more() {
        let eight = wearing(&[80, 70, 60, 50, 40, 30, 20, 70]);
        let sent = unpack(&pack(&eight)).expect("a block");
        assert_eq!(sent[..6], eight[..6]);
        assert_eq!(sent[6..8], [Some(Named::More); 2]);
        assert_eq!(sent[8], eight[8], "an item that has an id already");
        for beyond in [piece(LAST_ID + 1, 0), piece(0, 0), piece(9, 16)] {
            let mut look = wearing(&[80]);
            look[4] = beyond;
            let sent = unpack(&pack(&look)).expect("a block");
            assert_eq!((sent[1], sent[4]), (look[1], Some(Named::More)));
        }
    }

    #[test]
    fn a_block_that_lost_an_end_or_holds_what_pack_never_writes_names_nothing() {
        let whole = pack(&wearing(&[
            0x1_1111_1111,
            0x1_2222_2222,
            0x1_3333_3333,
            0x1_4444_4444,
            0x1_5555_5555,
        ]));
        for word in [0, 5, 6] {
            let mut lost = whole;
            lost[word] = 0;
            assert_eq!(unpack(&lost), None, "word {word}");
        }
        let mut unused = pack(&wearing(&[5]));
        set_field(&mut unused, FIRST_ID + ID_BITS, ID_BITS, 9);
        assert_eq!(unpack(&unused), None, "an id no slot names");
        for value in [MORE + 1, 127] {
            let mut beyond = pack(&[None; SLOTS]);
            set_field(&mut beyond, value_at(4), VALUE_BITS, value);
            assert_eq!(unpack(&beyond), None, "value {value}");
        }
    }

    #[test]
    fn the_older_forms_of_the_words_are_no_blocks() {
        assert!(is_block(&pack(&[None; SLOTS])));
        // A vanilla character; 0.5.9's halves with the Hair's tag in the high one; 0.5.8's Hair word.
        for first in [0, 0x4001_0000, 0x5653_4301] {
            assert!(!is_block(&[first, 0, 0, 0, 0, 0, 0]), "{first:#x}");
        }
    }
}
