//! The outfit in two layers: a skin's piece is worn over the slot's vanilla pick instead of replacing it. While a
//! piece is worn, its slot holds the piece's uuid, which every renderer of the game draws, and the slot's mark half
//! (`slots::mark`) holds the vanilla item under it as an index into its category's list. The game never reads those
//! bits but keeps them in every copy it makes of the character, so the menu, the file and the network all carry both
//! layers. A slot without a mark has the piece's template under it, the vanilla item the piece was copied from.
//!
//! The lists are the manager's, one per category for both genders, so a mark names the same item for either.

use super::slots::{self, Character};
use super::table::{Piece, Table};

/// The high bit of a mark half; the bits under it are the vanilla item's index in its category's list. A tag on the
/// wire (`wire`) leaves it clear.
const MARK: u16 = 0x8000;
/// The mark for nothing under the piece: the nil uuid, which the menu's None tile writes (Hats, Facial Hair and, with
/// Retrofit, Backpack) and no category's list holds.
const NOTHING: u16 = 0xffff;
/// The nil uuid, an empty slot.
pub const NIL: [u8; 16] = [0; 16];

/// The items of each category in the order the customization manager lists them.
pub trait Catalogue {
    fn uuid_at(&self, category: usize, index: usize) -> Option<[u8; 16]>;
    fn index_of(&self, category: usize, uuid: &[u8; 16]) -> Option<usize>;
}

/// The mark for the vanilla `uuid` of `category` (`NOTHING` for the nil uuid), or 0 (no mark) for an item the lists do
/// not hold or a mark cannot index.
pub fn mark(table: &Table, catalogue: &impl Catalogue, category: usize, uuid: &[u8; 16]) -> u16 {
    if *uuid == NIL {
        return NOTHING;
    }
    if table.is_ours(uuid) {
        return 0;
    }
    catalogue
        .index_of(category, uuid)
        .and_then(|index| u16::try_from(index).ok())
        .filter(|&index| index < NOTHING & !MARK)
        .map_or(0, |index| MARK | index)
}

/// Whether `half` is a mark, whatever item it names.
pub fn is_mark(half: u16) -> bool {
    half & MARK != 0
}

/// The piece `character` wears in `category`'s slot, with its index in the table.
pub fn worn<'t>(
    table: &'t Table,
    character: &Character,
    category: usize,
) -> Option<(usize, &'t Piece)> {
    table.piece(category, &slots::uuid(character, category))
}

/// The vanilla item the mark of `category`'s slot names, `NIL` for nothing under the piece, or `None` when the slot has
/// no mark or its mark names no listed vanilla item.
pub fn under(
    table: &Table,
    character: &Character,
    category: usize,
    catalogue: &impl Catalogue,
) -> Option<[u8; 16]> {
    let half = slots::mark(character, category);
    if !is_mark(half) {
        return None;
    }
    if half == NOTHING {
        return Some(NIL);
    }
    catalogue
        .uuid_at(category, usize::from(half & !MARK))
        .filter(|uuid| !table.is_ours(uuid))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::game::build::character;
    use crate::hooks::outfit::pieces::fixture::PIECES;
    use crate::hooks::outfit::pieces::slots::SLOTS;
    use crate::hooks::outfit::pieces::table::tests::{santa, with_skin};

    /// Each category lists three vanilla items, `[0x10 * category + index; 16]`, then the category's piece.
    pub struct Lists;

    impl Catalogue for Lists {
        fn uuid_at(&self, category: usize, index: usize) -> Option<[u8; 16]> {
            match index {
                0..=2 => Some([(0x10 * category + index) as u8; 16]),
                3 => PIECES
                    .iter()
                    .find(|piece| piece.category == category)
                    .map(|piece| piece.uuid),
                _ => None,
            }
        }

        fn index_of(&self, category: usize, uuid: &[u8; 16]) -> Option<usize> {
            (0..4).find(|&index| self.uuid_at(category, index).as_ref() == Some(uuid))
        }
    }

    pub fn vanilla(category: usize, index: usize) -> [u8; 16] {
        Lists.uuid_at(category, index).expect("a listed item")
    }

    #[test]
    fn a_listed_vanilla_item_is_marked_and_read_back() {
        let table = santa();
        for piece in &PIECES {
            let mut character = [0; character::SIZE];
            let item = vanilla(piece.category, 2);
            slots::set_uuid(&mut character, piece.category, piece.uuid);
            slots::set_mark(
                &mut character,
                piece.category,
                mark(&table, &Lists, piece.category, &item),
            );
            assert_eq!(
                under(&table, &character, piece.category, &Lists),
                Some(item),
                "{}",
                piece.name
            );
            assert_eq!(
                worn(&table, &character, piece.category).map(|(_, worn)| worn.name.as_str()),
                Some(piece.name)
            );
        }
    }

    #[test]
    fn every_category_marks_its_own_items_face_and_facial_hair_too() {
        let table = santa();
        let mut character = [0; character::SIZE];
        for category in 0..SLOTS {
            let item = vanilla(category, category % 3);
            slots::set_mark(
                &mut character,
                category,
                mark(&table, &Lists, category, &item),
            );
        }
        for category in 0..SLOTS {
            let item = vanilla(category, category % 3);
            assert_eq!(
                under(&table, &character, category, &Lists),
                Some(item),
                "{category}"
            );
        }
        // The colours the game reads stay as they were.
        assert_eq!(slots::colour(&character, 0), 0);
        assert_eq!(slots::colour(&character, 1), 0);
    }

    #[test]
    fn an_item_the_lists_do_not_hold_or_a_piece_gets_no_mark() {
        let table = with_skin();
        assert_eq!(mark(&table, &Lists, 3, &[0x77; 16]), 0);
        assert_eq!(mark(&table, &Lists, 3, &PIECES[2].uuid), 0);
        assert_eq!(mark(&table, &Lists, 3, &[0xe1; 16]), 0);
        assert_eq!(mark(&table, &Lists, 3, &vanilla(3, 0)), MARK);
    }

    #[test]
    fn a_category_with_two_pieces_wears_the_one_in_its_slot() {
        let table = with_skin();
        let mut character = [0; character::SIZE];
        assert_eq!(worn(&table, &character, 3), None);
        slots::set_uuid(&mut character, 3, [0xe1; 16]);
        assert_eq!(worn(&table, &character, 3).map(|(at, _)| at), Some(6));
        slots::set_uuid(&mut character, 3, PIECES[2].uuid);
        assert_eq!(worn(&table, &character, 3).map(|(at, _)| at), Some(2));
        assert_eq!(worn(&table, &character, 4), None);
    }

    #[test]
    fn a_half_that_is_no_mark_or_names_a_piece_has_nothing_under_it() {
        let table = santa();
        let mut character = [0; character::SIZE];
        for half in [0, 7, super::super::wire::codec::TAG | 2, MARK | 3, MARK | 9] {
            slots::set_mark(&mut character, 3, half);
            assert_eq!(under(&table, &character, 3, &Lists), None, "{half:#x}");
        }
        assert!(is_mark(MARK | 9));
        assert!(!is_mark(super::super::wire::codec::TAG | 2));
    }

    #[test]
    fn nothing_under_a_piece_is_marked_in_any_category_and_read_back_as_nil() {
        let table = santa();
        for category in [3, 7] {
            let mut character = [0; character::SIZE];
            assert_eq!(mark(&table, &Lists, category, &NIL), NOTHING);
            slots::set_mark(&mut character, category, NOTHING);
            assert_eq!(under(&table, &character, category, &Lists), Some(NIL));
        }
    }

    /// A list long enough to index items past what a mark holds.
    struct Long;

    impl Catalogue for Long {
        fn uuid_at(&self, _: usize, index: usize) -> Option<[u8; 16]> {
            let [high, low] = u16::try_from(index).ok()?.to_be_bytes();
            Some([1, high, low, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
        }

        fn index_of(&self, _: usize, uuid: &[u8; 16]) -> Option<usize> {
            (uuid[0] == 1).then(|| usize::from(u16::from_be_bytes([uuid[1], uuid[2]])))
        }
    }

    #[test]
    fn an_item_past_what_a_mark_holds_gets_no_mark() {
        let table = santa();
        for index in [0x7fff, 0x8000, 0xffff] {
            let item = Long.uuid_at(3, index).expect("listed");
            assert_eq!(mark(&table, &Long, 3, &item), 0, "{index:#x}");
        }
        let last = Long.uuid_at(3, 0x7ffe).expect("listed");
        assert_eq!(mark(&table, &Long, 3, &last), MARK | 0x7ffe);
    }
}
