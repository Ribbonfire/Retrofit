use super::super::legacy::{FACE, FACIAL_HAIR, HAIR};
use super::super::look::overflows;
pub use super::super::look::tests::{sent as as_sent, wearing as wearing_items};
use super::*;
use crate::game::build::character;
use crate::hooks::outfit::pieces::fixture::PIECES;
use crate::hooks::outfit::pieces::slots::{SLOTS, colour, set_colour};
use crate::hooks::outfit::pieces::table::tests::{santa, skin_piece, with_skin};
use crate::hooks::outfit::pieces::under::tests::{Lists, vanilla as listed};

/// Has `character` hold place 0 of each item, from slot 1 on; 0 for none.
pub fn hold_items(character: &mut Character, items: &[u64]) {
    let mut look = wearing_items(items);
    for (named, _) in look[1..]
        .iter_mut()
        .zip(items)
        .filter(|(_, item)| **item == 0)
    {
        *named = None;
    }
    hold_look(character, &look);
}

pub fn hold_look(character: &mut Character, look: &Look) {
    held::hold(character, look);
}

const SKIN_COLOUR: u32 = 3;
const HAIR_COLOUR: u32 = 7;

/// The tag number of the outfit's piece at `at` in `PIECES`.
fn number(at: usize) -> u16 {
    u16::try_from(at).expect("a place in PIECES")
}

/// A template per piece, unlike any listed item's uuid and any piece's.
fn templates() -> Templates {
    let mut templates = vec![None; PIECES.len()];
    for (at, template) in templates.iter_mut().enumerate() {
        *template = Some([0xa0 + at as u8; 16]);
    }
    templates
}

/// A vanilla character: the first listed item in every slot, the skin and hair colours, the other words 0.
fn vanilla() -> Character {
    let mut character = [0; character::SIZE];
    character[0] = 1;
    for slot in 0..SLOTS {
        set_uuid(&mut character, slot, listed(slot, 0));
    }
    set_colour(&mut character, 0, SKIN_COLOUR);
    set_colour(&mut character, HAIR, HAIR_COLOUR);
    character
}

/// Every piece worn, each over the second listed item of its slot.
fn wearing_all() -> Character {
    let mut character = vanilla();
    for piece in &PIECES {
        set_uuid(&mut character, piece.category, piece.uuid);
        let mark = under::mark(&santa(), &Lists, piece.category, &listed(piece.category, 1));
        set_mark(&mut character, piece.category, mark);
    }
    character
}

#[test]
fn the_whole_outfit_goes_out_as_the_items_under_it_and_comes_back() {
    let worn = wearing_all();
    let mut sent = worn;
    encode(&santa(), &mut sent, &templates(), &Lists);
    for (at, piece) in PIECES.iter().enumerate() {
        assert_eq!(uuid(&sent, piece.category), listed(piece.category, 1));
        assert_eq!(mark(&sent, piece.category), tag(number(at)));
    }
    assert_eq!(colour(&sent, 0), SKIN_COLOUR);
    assert_eq!(colour(&sent, HAIR), HAIR_COLOUR);
    let mut received = sent;
    decode(
        &santa(),
        &mut received,
        &templates(),
        &Lists,
        Skins::Shown,
        &[],
    );
    assert_eq!(received, worn);
}

#[test]
fn a_piece_with_nothing_under_it_goes_out_as_its_template_and_comes_back_the_same() {
    for (at, piece) in PIECES.iter().enumerate() {
        let mut worn = vanilla();
        set_uuid(&mut worn, piece.category, piece.uuid);
        let mut wire = worn;
        encode(&santa(), &mut wire, &templates(), &Lists);
        assert_eq!(uuid(&wire, piece.category), templates()[at].expect("set"));
        decode(&santa(), &mut wire, &templates(), &Lists, Skins::Shown, &[]);
        assert_eq!(wire, worn, "{}", piece.name);
    }
}

#[test]
fn a_hat_over_no_hat_goes_out_as_no_hat_and_comes_back_over_none() {
    const HAT: usize = 7;
    let (at, hat) = PIECES
        .iter()
        .enumerate()
        .find(|(_, piece)| piece.category == HAT)
        .expect("the hat");
    let mut worn = vanilla();
    set_uuid(&mut worn, HAT, hat.uuid);
    set_mark(
        &mut worn,
        HAT,
        under::mark(&santa(), &Lists, HAT, &under::NIL),
    );
    let mut wire = worn;
    encode(&santa(), &mut wire, &templates(), &Lists);
    assert_eq!(uuid(&wire, HAT), under::NIL);
    assert_eq!(mark(&wire, HAT), tag(number(at)));
    decode(&santa(), &mut wire, &templates(), &Lists, Skins::Shown, &[]);
    assert_eq!(wire, worn);
}

/// `Lists` with each piece's template listed too, after the piece, as the game's lists hold it.
struct ListsWithTemplates;

impl Catalogue for ListsWithTemplates {
    fn uuid_at(&self, category: usize, index: usize) -> Option<[u8; 16]> {
        let template = || {
            let at = PIECES.iter().position(|piece| piece.category == category)?;
            templates()[at]
        };
        if index == 4 {
            template()
        } else {
            Lists.uuid_at(category, index)
        }
    }

    fn index_of(&self, category: usize, uuid: &[u8; 16]) -> Option<usize> {
        (0..5).find(|&index| self.uuid_at(category, index).as_ref() == Some(uuid))
    }
}

#[test]
fn a_piece_over_its_listed_template_comes_back_over_it_and_goes_out_the_same() {
    for (at, piece) in PIECES.iter().enumerate() {
        let template = templates()[at].expect("set");
        let mut worn = vanilla();
        set_uuid(&mut worn, piece.category, piece.uuid);
        let mut wire = worn;
        encode(&santa(), &mut wire, &templates(), &ListsWithTemplates);
        let sent = wire;
        decode(
            &santa(),
            &mut wire,
            &templates(),
            &ListsWithTemplates,
            Skins::Shown,
            &[],
        );
        assert_eq!(uuid(&wire, piece.category), piece.uuid, "{}", piece.name);
        assert_eq!(
            under::under(&santa(), &wire, piece.category, &ListsWithTemplates),
            Some(template),
            "{}",
            piece.name
        );
        encode(&santa(), &mut wire, &templates(), &ListsWithTemplates);
        assert_eq!(wire, sent, "{}", piece.name);
    }
}

#[test]
fn a_vanilla_character_passes_both_ways_untouched() {
    let mut sent = vanilla();
    encode(&santa(), &mut sent, &templates(), &Lists);
    assert_eq!(sent, vanilla());
    decode(&santa(), &mut sent, &templates(), &Lists, Skins::Shown, &[]);
    assert_eq!(sent, vanilla());
}

#[test]
fn each_piece_alone_comes_back_alone() {
    for piece in &PIECES {
        let mut worn = vanilla();
        set_uuid(&mut worn, piece.category, piece.uuid);
        let under = under::mark(&santa(), &Lists, piece.category, &listed(piece.category, 2));
        set_mark(&mut worn, piece.category, under);
        let mut wire = worn;
        encode(&santa(), &mut wire, &templates(), &Lists);
        let tagged: Vec<usize> = (0..SLOTS).filter(|&slot| mark(&wire, slot) != 0).collect();
        assert_eq!(tagged, [piece.category], "{}", piece.name);
        decode(&santa(), &mut wire, &templates(), &Lists, Skins::Shown, &[]);
        assert_eq!(wire, worn, "{}", piece.name);
    }
}

#[test]
fn no_tag_or_mark_touches_the_colours_the_game_reads() {
    let mut wire = wearing_all();
    assert_eq!(
        (colour(&wire, 0), colour(&wire, HAIR)),
        (SKIN_COLOUR, HAIR_COLOUR)
    );
    encode(&santa(), &mut wire, &templates(), &Lists);
    assert_eq!(
        (colour(&wire, 0), colour(&wire, HAIR)),
        (SKIN_COLOUR, HAIR_COLOUR)
    );
    decode(&santa(), &mut wire, &templates(), &Lists, Skins::Shown, &[]);
    assert_eq!(
        (colour(&wire, 0), colour(&wire, HAIR)),
        (SKIN_COLOUR, HAIR_COLOUR)
    );
}

#[test]
fn a_vanilla_pick_changed_elsewhere_stays_under_the_piece() {
    // A game without Retrofit picked another dress; the word kept the tag.
    let mut wire = wearing_all();
    encode(&santa(), &mut wire, &templates(), &Lists);
    set_uuid(&mut wire, 3, listed(3, 2));
    decode(&santa(), &mut wire, &templates(), &Lists, Skins::Shown, &[]);
    let dress = PIECES
        .iter()
        .find(|piece| piece.category == 3)
        .expect("the dress");
    assert_eq!(uuid(&wire, 3), dress.uuid);
    assert_eq!(under::under(&santa(), &wire, 3, &Lists), Some(listed(3, 2)));
}

#[test]
fn a_vanilla_item_the_lists_do_not_hold_keeps_the_piece_with_its_template_under_it() {
    let mut wire = vanilla();
    set_uuid(&mut wire, 4, [0x77; 16]);
    let gloves = PIECES
        .iter()
        .position(|piece| piece.category == 4)
        .expect("the gloves");
    set_mark(&mut wire, 4, tag(number(gloves)));
    decode(&santa(), &mut wire, &templates(), &Lists, Skins::Shown, &[]);
    assert_eq!(uuid(&wire, 4), PIECES[gloves].uuid);
    assert_eq!(mark(&wire, 4), 0);
}

#[test]
fn a_mark_over_a_slot_without_its_piece_never_leaves() {
    // After the kill switch, the menu picked a vanilla item in the piece's slot without Retrofit.
    let mut wire = wearing_all();
    set_uuid(&mut wire, 5, listed(5, 2));
    encode(&santa(), &mut wire, &templates(), &Lists);
    assert_eq!(uuid(&wire, 5), listed(5, 2));
    assert_eq!(mark(&wire, 5), 0);
}

#[test]
fn a_received_character_never_decoded_goes_out_as_it_came() {
    // After the kill switch nothing is decoded, but the encoding goes on.
    let mut received = wearing_all();
    encode(&santa(), &mut received, &templates(), &Lists);
    let mut relayed = received;
    encode(&santa(), &mut relayed, &templates(), &Lists);
    assert_eq!(relayed, received);
}

#[test]
fn a_character_saved_by_0_5_8_and_never_decoded_goes_out_as_it_came() {
    // The old words pass on unchanged to a Retrofit that reads them, with skins in the table or without.
    for (table, templates) in [
        (santa(), templates()),
        (with_skins(), templates_with_skins()),
    ] {
        let mut sent = saved_by_0_5_8();
        encode(&table, &mut sent, &templates, &Lists);
        assert_eq!(sent, saved_by_0_5_8());
    }
}

#[test]
fn a_tag_over_one_of_our_uuids_is_dropped_and_the_slot_kept() {
    let mut wire = vanilla();
    let hat = &PIECES[0];
    set_uuid(&mut wire, hat.category, hat.uuid);
    set_mark(&mut wire, hat.category, tag(0));
    decode(&santa(), &mut wire, &templates(), &Lists, Skins::Shown, &[]);
    assert_eq!(uuid(&wire, hat.category), hat.uuid);
    assert_eq!(mark(&wire, hat.category), 0);
}

#[test]
fn a_half_that_only_looks_like_another_tag_is_left_alone() {
    let mut wire = vanilla();
    set_mark(&mut wire, 4, TAG | 0x40);
    let before = wire;
    encode(&santa(), &mut wire, &templates(), &Lists);
    decode(&santa(), &mut wire, &templates(), &Lists, Skins::Shown, &[]);
    assert_eq!(wire, before);
}

#[test]
fn without_its_template_a_tagged_piece_keeps_its_tag_through_a_read_and_a_save() {
    // A game update renamed the vanilla rend the piece was copied from: its template is not found.
    let mut file = wearing_all();
    encode(&santa(), &mut file, &templates(), &Lists);
    let mut missing = templates();
    missing[0] = None;
    let mut read = file;
    decode(&santa(), &mut read, &missing, &Lists, Skins::Shown, &[]);
    assert_eq!(
        uuid(&read, PIECES[0].category),
        listed(PIECES[0].category, 1)
    );
    assert_eq!(mark(&read, PIECES[0].category), tag(0));
    let mut saved = read;
    encode(&santa(), &mut saved, &missing, &Lists);
    assert_eq!(saved, file);
}

#[test]
fn without_its_template_a_piece_goes_out_as_it_is() {
    let mut templates = templates();
    templates[0] = None;
    let mut wire = wearing_all();
    let under = mark(&wire, PIECES[0].category);
    encode(&santa(), &mut wire, &templates, &Lists);
    assert_eq!(uuid(&wire, PIECES[0].category), PIECES[0].uuid);
    assert_eq!(mark(&wire, PIECES[0].category), under);
}

/// A character file as Retrofit 0.5.8 wrote it: every piece's slot holds the second listed item, and words 2 to 7 hold
/// the tags of the Hair, the dress, the gloves, the boots, the tights and the Hat.
fn saved_by_0_5_8() -> Character {
    let mut character = vanilla();
    for piece in &PIECES {
        set_uuid(&mut character, piece.category, listed(piece.category, 1));
    }
    let words = [
        0x5653_4301,
        0x5653_4302,
        0x5653_4303,
        0x5653_4304,
        0x5653_4305,
        0x5653_4300,
    ];
    for (word, value) in (2..).zip(words) {
        set_colour(&mut character, word, value);
    }
    character
}

#[test]
fn his_file_saved_by_0_5_8_comes_back_with_all_six_pieces_and_saves_in_halves() {
    let mut read = saved_by_0_5_8();
    decode(&santa(), &mut read, &templates(), &Lists, Skins::Shown, &[]);
    assert_eq!(read, wearing_all());
    assert_eq!(colour(&read, 7), 0, "the Hat's old word is cleared");
    let mut saved = read;
    encode(&santa(), &mut saved, &templates(), &Lists);
    for (at, piece) in PIECES.iter().enumerate() {
        assert_eq!(uuid(&saved, piece.category), listed(piece.category, 1));
        assert_eq!(
            mark(&saved, piece.category),
            tag(number(at)),
            "{}",
            piece.name
        );
    }
    let mut again = saved;
    decode(
        &santa(),
        &mut again,
        &templates(),
        &Lists,
        Skins::Shown,
        &[],
    );
    assert_eq!(again, wearing_all());
}

#[test]
fn an_old_tag_without_its_template_stays_in_the_file_as_a_tag_half() {
    let mut missing = templates();
    missing[0] = None;
    let hat = PIECES[0].category;
    let mut read = saved_by_0_5_8();
    decode(&santa(), &mut read, &missing, &Lists, Skins::Shown, &[]);
    assert_eq!(uuid(&read, hat), listed(hat, 1));
    assert_eq!(mark(&read, hat), tag(0));
    assert_eq!(colour(&read, 7), 0);
    let mut saved = read;
    encode(&santa(), &mut saved, &missing, &Lists);
    assert_eq!(mark(&saved, hat), tag(0));
    let mut found = saved;
    decode(
        &santa(),
        &mut found,
        &templates(),
        &Lists,
        Skins::Shown,
        &[],
    );
    assert_eq!(found, wearing_all());
}

#[test]
fn a_character_saved_by_0_5_8_read_before_the_outfit_came_is_dressed_once_it_has() {
    let mut read = saved_by_0_5_8();
    let nothing = Table::default();
    decode_shown(&nothing, &mut read, &Templates::default());
    assert_eq!(read, saved_by_0_5_8());
    assert!(reread(
        &santa(),
        &mut read,
        &templates(),
        &Lists,
        Skins::Shown,
        &[]
    ));
    assert_eq!(read, wearing_all());
}

#[test]
fn shown_plain_a_uuid_of_ours_that_came_in_is_taken_off_and_held() {
    let worn = wearing_all();
    let mut read = worn;
    decode(&santa(), &mut read, &templates(), &Lists, Skins::Plain, &[]);
    for piece in &PIECES {
        assert_eq!(uuid(&read, piece.category), listed(piece.category, 1));
    }
    decode_shown(&santa(), &mut read, &templates());
    assert_eq!(read, worn);
}

#[test]
fn a_character_in_halves_is_never_read_as_an_old_one() {
    let mut sent = wearing_all();
    encode(&santa(), &mut sent, &templates(), &Lists);
    for word in 0..SLOTS {
        assert_ne!(colour(&sent, word) >> 8, legacy::TAG >> 8, "word {word}");
    }
    // No half the format writes (nothing, any mark, any tag) is an old tag's high half.
    let old_high = (legacy::TAG >> 16) as u16;
    let written = [0]
        .into_iter()
        .chain(0x8000..=0xffff)
        .chain((0..PIECES.len()).map(|at| tag(number(at))));
    for half in written {
        assert_ne!(half, old_high, "{half:#x}");
    }
}

#[test]
fn the_skin_is_never_read_as_an_old_tag() {
    for at in 0..PIECES.len() {
        let mut character = vanilla();
        set_colour(&mut character, 0, legacy::TAG | at as u32);
        let before = character;
        decode(
            &santa(),
            &mut character,
            &templates(),
            &Lists,
            Skins::Shown,
            &[],
        );
        assert_eq!(character, before);
    }
    assert_eq!(legacy::word_of(FACE), None);
    assert_eq!(legacy::word_of(HAIR), Some(FACIAL_HAIR));
}

#[test]
fn an_old_tag_of_another_piece_in_a_slots_word_is_left_alone() {
    // The dress's word with the Hat's old tag: no piece of the dress's slot came with it.
    let mut character = vanilla();
    set_colour(&mut character, 3, legacy::TAG);
    let before = character;
    decode(
        &santa(),
        &mut character,
        &templates(),
        &Lists,
        Skins::Shown,
        &[],
    );
    assert_eq!(character, before);
}

/// The whole Santa outfit with a skin's dress in place of the outfit's, over the same second listed dress.
fn wearing_the_skins_dress() -> Character {
    let mut character = wearing_all();
    set_uuid(&mut character, 3, [0xe1; 16]);
    character
}

/// Each piece of `with_skin`'s table has a template; the skin's two after the outfit's six.
fn templates_with_skin() -> Templates {
    let mut templates = templates();
    templates.extend([Some([0xb1; 16]), Some([0xb2; 16])]);
    templates
}

#[test]
fn beside_a_skins_pieces_the_owners_outfit_goes_out_and_comes_back_the_same() {
    let worn = wearing_all();
    let (mut alone, mut beside) = (worn, worn);
    encode(&santa(), &mut alone, &templates(), &Lists);
    encode(&with_skin(), &mut beside, &templates_with_skin(), &Lists);
    assert_eq!(beside, alone);
    decode(
        &with_skin(),
        &mut beside,
        &templates_with_skin(),
        &Lists,
        Skins::Shown,
        &[],
    );
    assert_eq!(beside, worn);
}

#[test]
fn a_skins_piece_beside_the_owners_goes_out_as_the_item_under_it_in_a_block() {
    let worn = wearing_the_skins_dress();
    let mut wire = worn;
    let look = encode(&with_skin(), &mut wire, &templates_with_skin(), &Lists);
    assert_eq!(look[3], skin(42, 0));
    assert_eq!(look[4], Some(Named::Piece(Tag::Outfit(3))));
    assert_eq!(unread_words(&wire), block::pack(&look));
    assert_eq!(uuid(&wire, 3), listed(3, 1));
    assert_eq!(
        (colour(&wire, 0), colour(&wire, HAIR)),
        (SKIN_COLOUR, HAIR_COLOUR)
    );
    decode_shown(&with_skin(), &mut wire, &templates_with_skin());
    assert_eq!(wire, worn, "the outfit's pieces and the skin's");
    // With nothing under it, the piece goes out as its template.
    let mut bare = vanilla();
    set_uuid(&mut bare, 7, [0xe2; 16]);
    encode(&with_skin(), &mut bare, &templates_with_skin(), &Lists);
    assert_eq!((uuid(&bare, 7), named(&bare, 7)), ([0xb2; 16], skin(42, 1)));
}

#[test]
fn a_mark_is_cleared_in_a_category_whose_pieces_are_all_off() {
    let mut wire = wearing_all();
    set_uuid(&mut wire, 3, listed(3, 2));
    encode(&with_skin(), &mut wire, &templates_with_skin(), &Lists);
    assert_eq!((uuid(&wire, 3), mark(&wire, 3)), (listed(3, 2), 0));
}

/// The slot each of `with_skins`' pieces fills: all eight a skin may.
const WORN: [usize; 8] = [1, 2, 3, 4, 5, 6, 7, 8];

/// The Santa outfit and eight skin items, 81 to 88, each with one piece at place 2: 81's is hair, 88's a backpack.
fn with_skins() -> Table {
    let mut table = santa();
    for (category, uuid) in WORN.into_iter().zip(0xc0..) {
        let name = format!("Skin piece {uuid:#x}");
        let item = 80 + category as u64;
        (table.pieces).push(skin_piece(uuid, category, &name, item, 2));
    }
    table
}

/// Each piece of `with_skins` has a template, the skins' after the outfit's six.
fn templates_with_skins() -> Templates {
    let mut templates = templates();
    templates.extend((0..8).map(|at| Some([0xb0 + at; 16])));
    templates
}

/// A vanilla character wearing the skin pieces of `with_skins` for `slots`, each over the second listed item of its
/// slot.
fn wearing_skins(slots: &[usize]) -> Character {
    let table = with_skins();
    let mut character = vanilla();
    for &slot in slots {
        set_uuid(&mut character, slot, [0xbf + slot as u8; 16]);
        let mark = under::mark(&table, &Lists, slot, &listed(slot, 1));
        set_mark(&mut character, slot, mark);
    }
    character
}

fn skin(item: u64, place: u8) -> Option<Named> {
    Some(Named::Piece(Tag::Skin { item, place }))
}

fn named(character: &Character, slot: usize) -> Option<Named> {
    look(character)[slot]
}

/// `character` as it goes out from a game with every skin of `with_skins`, and what it names.
fn sent(character: &Character) -> (Character, Look) {
    let mut sent = *character;
    let look = encode(&with_skins(), &mut sent, &templates_with_skins(), &Lists);
    (sent, look)
}

fn decode_shown(table: &Table, character: &mut Character, templates: &Templates) {
    decode(table, character, templates, &Lists, Skins::Shown, &[]);
}

#[test]
fn five_skin_items_go_out_and_come_back() {
    let worn = wearing_skins(&[1, 3, 5, 7, 8]);
    let (mut wire, look) = sent(&worn);
    for (slot, named) in look.iter().enumerate() {
        let vanilla = listed(slot, usize::from(named.is_some()));
        assert_eq!(uuid(&wire, slot), vanilla, "slot {slot}");
    }
    let first = wire;
    decode_shown(&with_skins(), &mut wire, &templates_with_skins());
    assert_eq!(wire, worn);
    assert_eq!(sent(&wire).0, first);
}

#[test]
fn eight_skin_items_come_back_whole_with_the_look_they_went_out_with() {
    let worn = wearing_skins(&WORN);
    let (wire, look) = sent(&worn);
    assert!(overflows(&look));
    let mut read = wire;
    let (table, templates) = (with_skins(), templates_with_skins());
    decode(&table, &mut read, &templates, &Lists, Skins::Shown, &[look]);
    assert_eq!(read, worn);
    // Without the look, five are worn and the rest wait for a relay or for the look itself.
    let mut partly = wire;
    decode_shown(&table, &mut partly, &templates);
    assert_eq!(uuid(&partly, 5), uuid(&worn, 5));
    assert_eq!(
        (uuid(&partly, 6), named(&partly, 6)),
        (listed(6, 1), Some(Named::More))
    );
    assert_eq!(sent(&partly).0, wire, "passed on as it came");
    assert_eq!(
        full_look(&table, &templates, &partly),
        block::unpack(&unread_words(&wire)).expect("a block")
    );
    let again = |character: &mut Character, known: &[Look]| {
        reread(&table, character, &templates, &Lists, Skins::Shown, known)
    };
    assert!(!again(&mut partly, &[]));
    assert!(again(&mut partly, &[look]));
    assert_eq!(partly, worn);
    assert!(!again(&mut partly, &[look]), "a live one keeps all eight");
}

#[test]
fn shown_plain_a_skin_is_read_as_the_item_under_it_and_kept_for_when_it_is_shown_again() {
    let mut worn = wearing_skins(&[3, 2]);
    set_uuid(&mut worn, 7, PIECES[0].uuid);
    set_mark(
        &mut worn,
        7,
        under::mark(&santa(), &Lists, 7, &listed(7, 1)),
    );
    let (wire, look) = sent(&worn);
    let (table, templates) = (with_skins(), templates_with_skins());
    let mut plain = wire;
    decode(&table, &mut plain, &templates, &Lists, Skins::Plain, &[]);
    for slot in [2, 3, 7] {
        assert_eq!(uuid(&plain, slot), listed(slot, 1));
        assert_eq!(named(&plain, slot), look[slot]);
    }
    assert_eq!(sent(&plain).0, wire, "a save keeps the skins");
    reread(&table, &mut plain, &templates, &Lists, Skins::Shown, &[]);
    assert_eq!(plain, worn, "shown again");
}

#[test]
fn shown_plain_the_santa_outfit_is_read_as_the_items_under_it_and_kept_too() {
    let worn = wearing_all();
    let mut sent = worn;
    encode(&santa(), &mut sent, &templates(), &Lists);
    let mut plain = sent;
    decode(
        &santa(),
        &mut plain,
        &templates(),
        &Lists,
        Skins::Plain,
        &[],
    );
    assert_eq!(plain, sent);
    decode_shown(&santa(), &mut plain, &templates());
    assert_eq!(plain, worn);
}

#[test]
fn a_tag_kept_for_a_seen_skin_is_not_held_for_the_player() {
    let mut table = with_skins();
    let (wire, _) = sent(&wearing_skins(&[3]));
    assert!(names_a_held_skin(&table, &wire, 3));
    assert!(!names_a_held_skin(&table, &wire, 8), "another slot");
    table.pieces[PIECES.len() + 2].seen = true;
    assert!(!names_a_held_skin(&table, &wire, 3));
}

#[test]
fn a_viewer_without_the_skin_sees_the_item_under_it_and_passes_it_on() {
    let worn = wearing_skins(&[3, 2]);
    let (wire, look) = sent(&worn);
    // A Retrofit with the Santa outfit only: neither skin is installed.
    let mut seen = wire;
    decode_shown(&santa(), &mut seen, &templates());
    for slot in [2, 3] {
        assert_eq!(
            (uuid(&seen, slot), named(&seen, slot)),
            (listed(slot, 1), look[slot])
        );
    }
    assert_eq!(named_items(&seen), [82, 83]);
    let mut relayed = seen;
    encode(&santa(), &mut relayed, &templates(), &Lists);
    assert_eq!(relayed, wire);
    // One with only item 82 wears its piece and passes item 83's on.
    let mut table = with_skins();
    table.pieces.truncate(PIECES.len() + 2);
    let mut templates = templates_with_skins();
    templates.truncate(PIECES.len() + 2);
    let mut partly = wire;
    decode_shown(&table, &mut partly, &templates);
    assert_eq!(
        (uuid(&partly, 3), uuid(&partly, 2)),
        (listed(3, 1), uuid(&worn, 2))
    );
    encode(&table, &mut partly, &templates, &Lists);
    assert_eq!(partly, wire);
}

#[test]
fn a_block_never_decoded_goes_out_as_it_came_and_with_a_piece_put_on_over_it() {
    // After the kill switch nothing is decoded, but the encoding goes on.
    let (wire, mut look) = sent(&wearing_skins(&[2]));
    assert_eq!(sent(&wire).0, wire);
    let mut worn = wire;
    set_uuid(&mut worn, 4, [0xc3; 16]);
    look[4] = skin(84, 2);
    let (out, named) = sent(&worn);
    assert_eq!(named, look);
    assert_eq!(uuid(&out, 4), [0xb3; 16], "over its template");
    // The outfit's piece over the only skin leaves nothing of the block.
    let table = santa();
    let shirt = (table.pieces.iter()).find(|piece| piece.category == 3);
    let shirt = shirt.expect("the outfit has one").uuid;
    let (mut over, _) = sent(&wearing_skins(&[3]));
    let mut alone = vanilla();
    set_uuid(&mut over, 3, shirt);
    set_uuid(&mut alone, 3, shirt);
    assert_eq!(sent(&over), sent(&alone));
}

#[test]
fn a_piece_without_its_template_goes_out_as_it_is_and_is_not_named() {
    let mut templates = templates_with_skins();
    templates[PIECES.len() + 2] = None;
    let mut sent = wearing_skins(&[3, 4]);
    let look = encode(&with_skins(), &mut sent, &templates, &Lists);
    assert_eq!((uuid(&sent, 3), look[3]), ([0xc2; 16], None));
    assert_eq!(look[4], skin(84, 2));
    // A name held in the slot under that piece is dropped too.
    let mut over = vanilla();
    held::hold(&mut over, &wearing_items(&[1, 2, 3]));
    set_uuid(&mut over, 3, [0xc2; 16]);
    let look = encode(&with_skins(), &mut over, &templates, &Lists);
    assert_eq!(look, wearing_items(&[1, 2]));
    let mut alone = vanilla();
    let mut only = [None; SLOTS];
    only[3] = skin(1, 0);
    held::hold(&mut alone, &only);
    set_uuid(&mut alone, 3, [0xc2; 16]);
    encode(&with_skins(), &mut alone, &templates, &Lists);
    assert_eq!(unread_words(&alone), [0; 7]);
}

#[test]
fn once_the_last_skin_is_taken_off_the_words_are_clear() {
    let mut character = vanilla();
    held::hold(&mut character, &wearing_items(&[1, 2]));
    set_mark(&mut character, 1, 0);
    set_mark(&mut character, 2, 0);
    let (out, look) = sent(&character);
    assert_eq!(look, [None; SLOTS]);
    assert_eq!(out, vanilla());
}

#[test]
fn a_number_from_another_game_is_not_believed() {
    let mut received = vanilla();
    held::hold(&mut received, &wearing_items(&[81, 82]));
    decode_shown(&with_skins(), &mut received, &templates_with_skins());
    assert_eq!(received, vanilla());
}

#[test]
fn a_broken_block_is_read_as_a_vanilla_character() {
    let (mut broken, _) = sent(&wearing_skins(&[2, 3]));
    set_colour(&mut broken, 8, 1);
    assert_eq!(look(&broken), [None; SLOTS]);
    decode_shown(&with_skins(), &mut broken, &templates_with_skins());
    assert_eq!(unread_words(&broken), [0; 7]);
    assert_eq!(uuid(&broken, 3), listed(3, 1));
}

#[test]
fn a_block_is_never_read_as_0_5_8s_words() {
    // An item id whose bits put the Hat's old tag in word 7, the Hat's old word.
    let mut words = block::pack(&wearing_items(&[1]));
    words[5] = legacy::TAG;
    let mut character = vanilla();
    set_unread_words(&mut character, &words);
    assert_eq!(named_items(&character), []);
    decode_shown(&with_skins(), &mut character, &templates_with_skins());
    assert_eq!(uuid(&character, 7), listed(7, 0));
}
