//! Converts a character between its two forms (see `wire`): the vanilla one that goes out, and the one this process
//! holds, wearing our pieces.

use std::array;

use super::super::outfit;
use super::super::slots::{
    Character, mark, set_mark, set_unread_words, set_uuid, unread_words, uuid,
};
use super::super::switch::Skins;
use super::super::table::{Table, Tag, Templates};
use super::super::under::{self, Catalogue};
use super::look::{Look, Named, completed};
use super::{block, held, legacy};

/// The bit of a tag half. The piece's tag number (`table::Piece::tag`) sits in the bits below it, and the mark bit
/// (`under`) is clear.
pub const TAG: u16 = 0x4000;

/// Turns `character` into its outgoing form and returns what it names. Each slot holding a piece of ours gets the
/// vanilla item under it, or the piece's template when there is none. If the character names any skin besides the
/// Santa outfit, the unread words become a block; otherwise the outfit's pieces get their tags and every other half
/// goes out unchanged, Retrofit 0.5.8's words included. A character that was never decoded therefore goes on exactly
/// as it was received.
pub fn encode(
    table: &Table,
    character: &mut Character,
    templates: &Templates,
    catalogue: &impl Catalogue,
) -> Look {
    let look = undress(table, character, templates, catalogue);
    let is_outfit = |named: &Named| matches!(named, Named::Piece(Tag::Outfit(_)));
    if look.iter().flatten().all(is_outfit) {
        held::hold(character, &look);
    } else {
        set_unread_words(character, &block::pack(&look));
    }
    look
}

/// Takes off every piece of ours that has a template and returns what `character` names, worn or held. A mark left in
/// a slot that wears nothing of ours (the menu picked there without us after the kill switch tripped) is cleared. A
/// piece whose template is unknown stays on and is not named.
fn undress(
    table: &Table,
    character: &mut Character,
    templates: &Templates,
    catalogue: &impl Catalogue,
) -> Look {
    let mut look = look(character);
    if block::is_block(&unread_words(character)) {
        set_unread_words(character, &Default::default());
    }
    for category in table.categories() {
        let half = mark(character, category);
        match under::worn(table, character, category) {
            Some((at, piece)) => {
                let template = template(templates, at);
                look[category] = template.map(|_| Named::Piece(piece.tag));
                if let Some(template) = template {
                    let item = under::under(table, character, category, catalogue);
                    set_uuid(character, category, item.unwrap_or(template));
                    set_mark(character, category, 0);
                } else if half == held::HELD {
                    set_mark(character, category, 0);
                }
            }
            None => {
                let known = (table.pieces.iter().enumerate()).any(|(at, piece)| {
                    piece.category == category && template(templates, at).is_some()
                });
                if known && under::is_mark(half) {
                    set_mark(character, category, 0);
                }
            }
        }
    }
    look
}

/// Reads a live character again for `shown`, filling in from `known` what its own block lacks, and returns whether
/// that changed it. A character read while the Santa outfit was missing still holds Retrofit 0.5.8's whole-word tags;
/// they are upgraded here.
pub fn reread(
    table: &Table,
    character: &mut Character,
    templates: &Templates,
    catalogue: &impl Catalogue,
    shown: Skins,
    known: &[Look],
) -> bool {
    let before = *character;
    if !block::is_block(&unread_words(character)) {
        legacy::upgrade_tags(table, character);
    }
    let look = undress(table, character, templates, catalogue);
    let look = completed(&look, known);
    dress(table, character, templates, catalogue, shown, look);
    *character != before
}

/// Puts an incoming character into this process' form. `known` may name what its block had no room for. A character
/// wearing one of our uuids (sent by a Retrofit whose serializer calls were not retargeted) is undressed first, like a
/// live one.
pub fn decode(
    table: &Table,
    character: &mut Character,
    templates: &Templates,
    catalogue: &impl Catalogue,
    shown: Skins,
    known: &[Look],
) {
    if !block::is_block(&unread_words(character)) {
        held::distrust(character);
    }
    reread(table, character, templates, catalogue, shown, known);
}

/// Puts each piece of ours that `look` names on over the slot's current item, which the mark then names (no mark when
/// the lists cannot name the item or it is one of ours; the template stands in then). The rest is held: a piece
/// without its template, so a game whose template went missing keeps it for a later read that finds it; a skin that is
/// not installed; and, with `shown` plain, every piece.
fn dress(
    table: &Table,
    character: &mut Character,
    templates: &Templates,
    catalogue: &impl Catalogue,
    shown: Skins,
    mut look: Look,
) {
    for (at, piece) in table.pieces.iter().enumerate() {
        let category = piece.category;
        let named = look[category] == Some(Named::Piece(piece.tag));
        if shown == Skins::Plain || !named || template(templates, at).is_none() {
            continue;
        }
        let item = uuid(character, category);
        set_uuid(character, category, piece.uuid);
        let under = under::mark(table, catalogue, category, &item);
        set_mark(character, category, under);
        look[category] = None;
    }
    held::hold(character, &look);
}

/// What `character` names but does not wear, in either form: as received, or as this process holds it.
fn look(character: &Character) -> Look {
    let words = unread_words(character);
    if block::is_block(&words) {
        return block::unpack(&words).unwrap_or_default();
    }
    array::from_fn(|slot| match mark(character, slot) {
        held::HELD => held::named(character, slot),
        half => {
            let number = half.checked_sub(TAG)?;
            (number < u16::from(outfit::PIECES)).then_some(Named::Piece(Tag::Outfit(number)))
        }
    })
}

/// What `character` names, worn or not: the look `undress` would return.
pub fn full_look(table: &Table, templates: &Templates, character: &Character) -> Look {
    let mut look = look(character);
    for category in table.categories() {
        if let Some((at, piece)) = under::worn(table, character, category) {
            look[category] = template(templates, at).map(|_| Named::Piece(piece.tag));
        }
    }
    look
}

/// Whether `category`'s slot names one of the player's own pieces without wearing it, because it was read with the
/// skins plain or without the piece's template. A later read still puts the piece back on.
pub fn names_a_held_skin(table: &Table, character: &Character, category: usize) -> bool {
    let named = look(character)[category];
    (table.pieces.iter()).any(|piece| {
        !piece.seen && piece.category == category && named == Some(Named::Piece(piece.tag))
    })
}

/// The Workshop items of the pieces `character` names but does not wear, each once. The Santa outfit's item is
/// named by the outfit's tags, Retrofit 0.5.8's whole words included.
pub fn named_items(character: &Character) -> Vec<u64> {
    let mut items = Vec::new();
    if !block::is_block(&unread_words(character)) && legacy::names_the_outfit(character) {
        items.push(outfit::ITEM);
    }
    for named in look(character).into_iter().flatten() {
        let item = match named {
            Named::Piece(Tag::Skin { item, .. }) => Some(item),
            Named::Piece(Tag::Outfit(_)) => Some(outfit::ITEM),
            Named::More => None,
        };
        if let Some(item) = item
            && !items.contains(&item)
        {
            items.push(item);
        }
    }
    items
}

const _: () = assert!(TAG | (outfit::PIECES as u16) < held::HELD);

pub fn tag(number: u16) -> u16 {
    TAG | number
}

/// Whether `half` is a tag, the outfit's or a held skin's.
pub fn is_tag(half: u16) -> bool {
    !under::is_mark(half) && half & TAG != 0
}

/// The template of the piece at `at` in the table, once the loader has filled it in.
fn template(templates: &Templates, at: usize) -> Option<[u8; 16]> {
    templates.get(at).copied().flatten()
}

#[cfg(test)]
pub mod tests;
