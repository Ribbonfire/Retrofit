//! The Santa outfit as the tests use it: six pieces, one per slot it fills, as 0.5.9 knew them.

use super::outfit;
use super::table::{self, Table, Tag};

pub struct Piece {
    pub uuid: [u8; 16],
    pub category: usize,
    pub name: &'static str,
    /// The end of the female rend path of the vanilla item this piece copies.
    pub template: &'static str,
}

const fn piece(uuid: u8, category: usize, name: &'static str, template: &'static str) -> Piece {
    Piece {
        uuid: [uuid; 16],
        category,
        name,
        template,
    }
}

pub const PIECES: [Piece; 6] = [
    piece(0xd0, 7, "Santa hat", "char_female_outfit_golf_hat.rend"),
    piece(0xd1, 1, "Santa hair", "char_female_hair_01.rend"),
    piece(0xd2, 3, "Santa dress", "char_female_body_jacket.rend"),
    piece(0xd3, 4, "Santa gloves", "char_female_body_gloves.rend"),
    piece(0xd4, 5, "Santa boots", "char_female_body_shoes.rend"),
    piece(0xd5, 6, "Santa tights", "char_female_body_pants.rend"),
];

/// The outfit in a table of its own, each piece at its place and tagged by it.
pub fn table() -> Table {
    let pieces = (PIECES.iter().zip(0..))
        .map(|(piece, number)| {
            let file = piece.name.to_lowercase().replace(' ', "_");
            table::Piece {
                uuid: piece.uuid,
                item: outfit::ITEM,
                category: piece.category,
                name: piece.name.to_owned(),
                names: Vec::new(),
                female: format!("$CONTENT_rends/{file}.rend"),
                male: None,
                icon: format!("$CONTENT_outfit/icons/{file}.png"),
                template: piece.template.to_owned(),
                tag: Tag::Outfit(number),
                seen: false,
            }
        })
        .collect();
    Table { pieces }
}
