//! The community skins' pieces. Every part of `pieces` consults this table rather than keeping a list of its own. A
//! piece's files lie in a content folder the game knows as `$CONTENT_<key>`, one folder per skin item, and a category
//! may hold any number of pieces.
//!
//! The process' table arrives with the game's items and grows when a skin another player wears is brought in
//! (`seen`). Each growth publishes a new table with the old one at its start, so a piece keeps its index. The old table
//! is never freed, because a reader may still hold it.

use std::ptr;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicPtr, Ordering};

use super::lists::Lists;

/// Each piece's template uuid, in the table's order; `None` for a piece the loader could not put in.
pub type Templates = Vec<Option<[u8; 16]>>;

/// A folder the game will know as `$CONTENT_<key>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Content {
    /// A uuid as text, the way the game names a mod's content by its local id.
    pub key: String,
    /// The path as the game will read it, with forward slashes.
    pub folder: String,
}

impl Content {
    /// `$CONTENT_<key>`.
    pub fn variable(&self) -> String {
        format!("$CONTENT_{}", self.key)
    }
}

/// What names a piece on the wire (`wire`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    /// A piece of the Santa outfit (`outfit`) by its place in it, as Retrofit 0.5.8 named it.
    Outfit(u16),
    /// A skin's piece by its Workshop item and its place in the item.
    Skin { item: u64, place: u8 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// In the game's byte order, the order the uuid is written in.
    pub uuid: [u8; 16],
    /// Its Workshop item.
    pub item: u64,
    pub category: usize,
    pub name: String,
    /// Its name in other languages: the game's language folder and the name in it.
    pub names: Vec<(String, String)>,
    /// The female rend, as the game reads it.
    pub female: String,
    /// The male rend, as the game reads it; without one a male character wears the template.
    pub male: Option<String>,
    /// The tile's PNG, as the game reads it.
    pub icon: String,
    /// The end of the female rend path of the vanilla item this piece copies.
    pub template: String,
    /// What names the piece on the wire.
    pub tag: Tag,
    /// Here only because another player wears it: drawn on whoever wears it, with no tile in the character menu.
    pub seen: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Table {
    pub pieces: Vec<Piece>,
}

/// The process' pieces, with each one's template.
#[derive(Debug, Clone)]
pub struct Pieces {
    pub table: Table,
    pub templates: Templates,
    pub lists: Lists,
}

static PIECES: AtomicPtr<Pieces> = AtomicPtr::new(ptr::null_mut());

impl Table {
    /// The community skins' Workshop items the player has, in order.
    pub fn skin_items(&self) -> Vec<u64> {
        let mut items: Vec<u64> = (self.pieces.iter())
            .filter(|piece| !piece.seen)
            .map(|piece| piece.item)
            .collect();
        items.sort_unstable();
        items.dedup();
        items
    }

    pub fn is_ours(&self, uuid: &[u8]) -> bool {
        self.pieces.iter().any(|piece| piece.uuid == uuid)
    }

    /// The piece of `category` with `uuid`, with its index in `pieces`.
    pub fn piece(&self, category: usize, uuid: &[u8; 16]) -> Option<(usize, &Piece)> {
        self.pieces
            .iter()
            .enumerate()
            .find(|(_, piece)| piece.category == category && piece.uuid == *uuid)
    }

    /// The categories that hold a piece, each once, in order.
    pub fn categories(&self) -> impl Iterator<Item = usize> + '_ {
        let mut categories: Vec<usize> = self.pieces.iter().map(|piece| piece.category).collect();
        categories.sort_unstable();
        categories.dedup();
        categories.into_iter()
    }

    /// Whether the item `item` has a piece here.
    pub fn holds(&self, item: u64) -> bool {
        self.pieces.iter().any(|piece| piece.item == item)
    }

    /// Why the skin with `pieces` cannot join the table: its item is already in.
    pub fn refusal(&self, pieces: &[Piece]) -> Option<String> {
        (pieces.iter())
            .find(|piece| self.holds(piece.item))
            .map(|piece| format!("item {} is in already", piece.item))
    }
}

/// Makes `pieces` the process' table.
pub fn publish(pieces: Pieces) {
    PIECES.store(Box::leak(Box::new(pieces)), Ordering::Release);
}

/// The process' pieces, once the game's items are loaded.
pub fn get() -> Option<&'static Pieces> {
    // SAFETY: null, or what `publish` leaked, which is never written again.
    unsafe { PIECES.load(Ordering::Acquire).as_ref() }
}

/// How many community skins' Workshop items the player has in the game, once its items are loaded.
pub fn skin_items() -> Option<usize> {
    skin_item_ids().map(<[u64]>::len)
}

/// Whether the Workshop item `item` is a community skin the player has in the game: the MODS panel's SKIN tag.
pub fn is_skin_item(item: u64) -> bool {
    skin_item_ids().is_some_and(|items| items.binary_search(&item).is_ok())
}

/// The player's community skins' Workshop items, in order, once the game's items are loaded. They are listed once: a
/// skin brought in later is never the player's own.
fn skin_item_ids() -> Option<&'static [u64]> {
    static ITEMS: OnceLock<Vec<u64>> = OnceLock::new();
    let pieces = get()?;
    Some(ITEMS.get_or_init(|| pieces.table.skin_items()))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::hooks::outfit::pieces::{fixture, outfit};

    /// The Santa outfit alone.
    pub fn santa() -> Table {
        fixture::table()
    }

    /// A skin's piece, `uuid` in each byte of its uuid.
    pub fn skin_piece(uuid: u8, category: usize, name: &str, item: u64, place: u8) -> Piece {
        Piece {
            uuid: [uuid; 16],
            item,
            category,
            name: name.to_owned(),
            names: Vec::new(),
            female: format!("$CONTENT_rends/{name}.rend"),
            male: None,
            icon: format!("$CONTENT_{item}/{name}.png"),
            template: "char_female_body_jacket.rend".to_owned(),
            tag: Tag::Skin { item, place },
            seen: false,
        }
    }

    /// The Santa outfit and skin item 42 with a second dress (place 0) and a cap (place 1).
    pub fn with_skin() -> Table {
        let mut table = santa();
        table.pieces.extend([
            skin_piece(0xe1, 3, "Blue dress", 42, 0),
            skin_piece(0xe2, 7, "Cap", 42, 1),
        ]);
        table
    }

    #[test]
    fn a_piece_is_found_by_its_category_and_uuid() {
        let table = with_skin();
        let (at, dress) = table.piece(3, &[0xe1; 16]).expect("the skin's dress");
        assert_eq!((at, dress.name.as_str()), (6, "Blue dress"));
        assert_eq!(table.piece(4, &[0xe1; 16]), None);
        assert!(table.is_ours(&[0xe2; 16]));
        assert!(!table.is_ours(&[0xe3; 16]));
    }

    #[test]
    fn the_players_skin_items_are_listed_once_each_in_order_the_seen_ones_aside() {
        let mut table = with_skin();
        table.pieces.push(skin_piece(0xe3, 3, "Coat", 7, 0));
        table.pieces.push(Piece {
            seen: true,
            ..skin_piece(0xe4, 3, "Seen", 8, 0)
        });
        assert_eq!(table.skin_items(), [7, 42, outfit::ITEM]);
    }

    #[test]
    fn the_categories_come_once_each_in_order() {
        let table = with_skin();
        assert_eq!(table.categories().collect::<Vec<_>>(), [1, 3, 4, 5, 6, 7]);
        assert_eq!(Table::default().categories().count(), 0);
    }

    #[test]
    fn an_item_already_in_is_refused() {
        let table = with_skin();
        let coat = |item| skin_piece(0xe3, 3, "Coat", item, 0);
        assert_eq!(table.refusal(&[coat(43)]), None);
        assert_eq!(
            table.refusal(&[coat(42)]),
            Some("item 42 is in already".to_owned())
        );
    }
}
