use super::*;
use crate::game::build::character;
use crate::hooks::outfit::pieces::fixture::PIECES;
use crate::hooks::outfit::pieces::table::tests::{santa, with_skin};
use crate::hooks::outfit::pieces::under::tests::{Lists, vanilla as listed};
use crate::hooks::outfit::pieces::wire::codec::tests::hold_items;

const HAIR: usize = 1;
const HAT: usize = 7;

/// A template per piece, unlike any listed item's uuid.
fn templates() -> Templates {
    let mut templates = vec![None; PIECES.len()];
    for (at, template) in templates.iter_mut().enumerate() {
        *template = Some([0xa0 + at as u8; 16]);
    }
    templates
}

fn piece(category: usize) -> (usize, &'static super::super::fixture::Piece) {
    PIECES
        .iter()
        .enumerate()
        .find(|(_, piece)| piece.category == category)
        .expect("a piece of the category")
}

/// `picked` with `table`, whose templates are `templates`.
fn picked_in(
    table: &Table,
    templates: &Templates,
    before: &Character,
    category: usize,
    clicked: [u8; 16],
) -> Character {
    let mut after = *before;
    slots::set_uuid(&mut after, category, clicked);
    let pick = pick(table, before, category, clicked, &Lists, templates);
    if let Some(mark) = pick.mark {
        slots::set_mark(&mut after, category, mark);
    }
    if let Some(slot) = pick.slot {
        slots::set_uuid(&mut after, category, slot);
    }
    after
}

/// The first listed item in every slot.
fn vanilla() -> Character {
    let mut character = [0; character::SIZE];
    for slot in 0..SLOTS {
        slots::set_uuid(&mut character, slot, listed(slot, 0));
    }
    character
}

/// `category`'s piece worn over its slot's listed item `under`.
fn wearing(category: usize, under: usize) -> Character {
    let mut character = vanilla();
    slots::set_uuid(&mut character, category, piece(category).1.uuid);
    let mark = under::mark(&santa(), &Lists, category, &listed(category, under));
    slots::set_mark(&mut character, category, mark);
    character
}

/// The menu's customization after the game's pick of `clicked` and ours.
fn picked(before: &Character, category: usize, clicked: [u8; 16]) -> Character {
    picked_in(&santa(), &templates(), before, category, clicked)
}

fn frames(character: &Character, category: usize) -> Vec<Frame> {
    (0..4)
        .map(|index| listed(category, index))
        .map(|tile| frame(&santa(), character, category, tile, &Lists, &templates()))
        .collect()
}

#[test]
fn a_piece_picked_over_a_vanilla_pick_goes_over_it() {
    for piece in &PIECES {
        let mut before = vanilla();
        slots::set_uuid(&mut before, piece.category, listed(piece.category, 2));
        let after = picked(&before, piece.category, piece.uuid);
        let pick = pick(
            &santa(),
            &before,
            piece.category,
            piece.uuid,
            &Lists,
            &templates(),
        );
        assert_eq!(
            pick.slot, None,
            "the game's own write and apply: {}",
            piece.name
        );
        assert_eq!(after, wearing(piece.category, 2), "{}", piece.name);
    }
}

#[test]
fn a_vanilla_item_picked_under_the_worn_piece_goes_under_it() {
    for piece in &PIECES {
        let before = wearing(piece.category, 1);
        let after = picked(&before, piece.category, listed(piece.category, 2));
        assert_eq!(after, wearing(piece.category, 2), "{}", piece.name);
        let pick = pick(
            &santa(),
            &before,
            piece.category,
            listed(piece.category, 2),
            &Lists,
            &templates(),
        );
        assert_eq!(
            pick.slot,
            Some(piece.uuid),
            "written back and applied: {}",
            piece.name
        );
    }
}

#[test]
fn the_worn_piece_picked_again_comes_off_and_leaves_the_item_under_it() {
    for piece in &PIECES {
        let before = wearing(piece.category, 2);
        let after = picked(&before, piece.category, piece.uuid);
        let mut expected = vanilla();
        slots::set_uuid(&mut expected, piece.category, listed(piece.category, 2));
        assert_eq!(after, expected, "{}", piece.name);
    }
}

#[test]
fn the_worn_piece_with_nothing_under_it_comes_off_to_its_template() {
    let (at, hair) = piece(HAIR);
    let mut before = vanilla();
    slots::set_uuid(&mut before, HAIR, hair.uuid);
    let after = picked(&before, HAIR, hair.uuid);
    assert_eq!(slots::uuid(&after, HAIR), templates()[at].expect("set"));
    assert_eq!(slots::mark(&after, HAIR), 0);
}

#[test]
fn vanilla_over_vanilla_is_the_games_own() {
    let before = vanilla();
    let pick = pick(&santa(), &before, 3, listed(3, 1), &Lists, &templates());
    assert_eq!(pick, Pick::default());
}

#[test]
fn a_pick_in_a_category_without_a_piece_touches_only_its_own_half() {
    const FACE: usize = 0;
    const FACIAL_HAIR: usize = 2;
    let mut worn = wearing(HAIR, 2);
    // The skin and hair colours the game reads, with bits a mark would have.
    slots::set_colour(&mut worn, FACE, 0x8001_8001);
    slots::set_colour(&mut worn, HAIR, 0xffff_ffff);
    // A leftover mark in the Face's half, beside the Hair's in the same word.
    slots::set_mark(
        &mut worn,
        FACE,
        under::mark(&santa(), &Lists, FACE, &listed(FACE, 1)),
    );
    let after = picked(&worn, FACE, listed(FACE, 2));
    assert_eq!(slots::mark(&after, FACE), 0);
    assert_eq!(
        under::under(&santa(), &after, HAIR, &Lists),
        Some(listed(HAIR, 2))
    );
    assert_eq!(slots::colour(&after, FACE), 0x8001_8001);
    assert_eq!(slots::colour(&after, HAIR), 0xffff_ffff);
    // A tag no piece here matches goes with the item it came with, the outfit's or a skin's; a half that is neither is
    // left as it came.
    for (half, mark) in [
        (super::super::wire::codec::TAG | 1, Some(0)),
        (0x6000, Some(0)),
        (0x1234, None),
    ] {
        let mut tagged = after;
        slots::set_mark(&mut tagged, FACIAL_HAIR, half);
        assert_eq!(
            pick(
                &santa(),
                &tagged,
                FACIAL_HAIR,
                listed(FACIAL_HAIR, 1),
                &Lists,
                &templates()
            ),
            Pick { mark, slot: None },
            "{half:#x}"
        );
    }
}

#[test]
fn a_mark_left_over_a_vanilla_slot_is_cleared_at_the_next_pick() {
    let mut before = vanilla();
    slots::set_mark(
        &mut before,
        3,
        under::mark(&santa(), &Lists, 3, &listed(3, 2)),
    );
    let after = picked(&before, 3, listed(3, 1));
    assert_eq!(slots::mark(&after, 3), 0);
    assert_eq!(slots::uuid(&after, 3), listed(3, 1));
}

#[test]
fn a_pick_that_moves_the_mark_or_the_slot_redraws_the_grid() {
    let (_, hair) = piece(HAIR);
    let cases = [
        // A piece over a vanilla pick: only the mark moves, after the game's redraw.
        (vanilla(), hair.uuid, true),
        // A vanilla item under the worn piece, and the worn piece taken off: the slot is written back.
        (wearing(HAIR, 1), listed(HAIR, 2), true),
        (wearing(HAIR, 1), hair.uuid, true),
        // Vanilla over vanilla: the game's own pick and redraw.
        (vanilla(), listed(HAIR, 2), false),
    ];
    for (before, clicked, redraws) in cases {
        let mut picked = before;
        slots::set_uuid(&mut picked, HAIR, clicked);
        let pick = pick(&santa(), &before, HAIR, clicked, &Lists, &templates());
        assert_eq!(pick.redraws(&picked, HAIR), redraws, "{pick:?}");
    }
}

#[test]
fn none_picked_under_the_hat_is_kept_framed_and_left_when_it_comes_off() {
    let (_, hat) = piece(HAT);
    let worn = wearing(HAT, 1);
    let none_under = picked(&worn, HAT, under::NIL);
    assert_eq!(slots::uuid(&none_under, HAT), hat.uuid);
    assert_eq!(
        under::under(&santa(), &none_under, HAT, &Lists),
        Some(under::NIL)
    );
    assert_eq!(
        frame(&santa(), &none_under, HAT, under::NIL, &Lists, &templates()),
        Frame::Yellow
    );
    assert_eq!(
        frame(
            &santa(),
            &none_under,
            HAT,
            listed(HAT, 1),
            &Lists,
            &templates()
        ),
        Frame::Game
    );
    let off = picked(&none_under, HAT, hat.uuid);
    assert_eq!(slots::uuid(&off, HAT), under::NIL);
    // A hat put on over no hat keeps nothing under it.
    let mut bare = vanilla();
    slots::set_uuid(&mut bare, HAT, under::NIL);
    let on = picked(&bare, HAT, hat.uuid);
    assert_eq!(under::under(&santa(), &on, HAT, &Lists), Some(under::NIL));
}

#[test]
fn the_none_tile_is_the_nil_uuids_and_every_other_tile_its_items() {
    assert_eq!(
        tile_uuid(b"a47e35d6-a1fe-4274-a080-9ea71134679a_male"),
        Some(under::NIL)
    );
    let item = listed(HAT, 2);
    let name = format!("{}_female", retrofit_skins::uuid::text(&item));
    assert_eq!(tile_uuid(name.as_bytes()), Some(item));
    assert_eq!(tile_uuid(b"MainPanel"), None);
}

#[test]
fn on_off_on_again_ends_as_it_began() {
    let (_, hair) = piece(HAIR);
    let start = wearing(HAIR, 1);
    let off = picked(&start, HAIR, hair.uuid);
    let on = picked(&off, HAIR, hair.uuid);
    assert_eq!(on, start);
}

#[test]
fn the_worn_piece_is_blue_and_the_item_under_it_yellow() {
    for piece in &PIECES {
        let character = wearing(piece.category, 1);
        assert_eq!(
            frames(&character, piece.category),
            [Frame::Game, Frame::Yellow, Frame::Game, Frame::Blue],
            "{}",
            piece.name
        );
    }
}

#[test]
fn with_no_piece_worn_every_tile_is_the_games() {
    let mut character = vanilla();
    // Even a leftover mark names no yellow tile while no piece is worn.
    slots::set_mark(
        &mut character,
        3,
        under::mark(&santa(), &Lists, 3, &listed(3, 1)),
    );
    assert_eq!(
        frames(&character, 3),
        [Frame::Game, Frame::Game, Frame::Game, Frame::Game]
    );
}

#[test]
fn a_piece_with_nothing_under_it_has_its_template_yellow() {
    let (at, hair) = piece(HAIR);
    let mut character = vanilla();
    slots::set_uuid(&mut character, HAIR, hair.uuid);
    let template = templates()[at].expect("set");
    assert_eq!(
        frame(&santa(), &character, HAIR, template, &Lists, &templates()),
        Frame::Yellow
    );
    assert_eq!(
        frame(
            &santa(),
            &character,
            HAIR,
            listed(HAIR, 0),
            &Lists,
            &templates()
        ),
        Frame::Game
    );
}

#[test]
fn the_grid_of_another_category_is_left_to_the_game() {
    let character = wearing(3, 1);
    assert_eq!(
        frames(&character, 4),
        [Frame::Game, Frame::Game, Frame::Game, Frame::Game]
    );
}

#[test]
fn the_blue_atlas_is_the_one_of_the_games_height() {
    let heights = || frames::ATLASES.map(|(height, _, _)| height);
    assert_eq!(nearest(108, heights()), Some(108));
    assert_eq!(nearest(216, heights()), Some(216));
    assert_eq!(nearest(100, heights()), Some(108));
    assert_eq!(nearest(2000, heights()), Some(216));
    assert_eq!(nearest(1, heights()), Some(72));
    assert_eq!(nearest(0, heights()), None);
    assert_eq!(nearest(-5, heights()), None);
}

#[test]
fn another_piece_of_the_worn_ones_category_takes_its_place_over_the_same_item() {
    let table = with_skin();
    let mut templates = templates();
    templates.extend([Some([0xb1; 16]), Some([0xb2; 16])]);
    let owners_dress = piece(3).1.uuid;
    let before = wearing(3, 1);
    let skins = picked_in(&table, &templates, &before, 3, [0xe1; 16]);
    assert_eq!(slots::uuid(&skins, 3), [0xe1; 16]);
    assert_eq!(under::under(&table, &skins, 3, &Lists), Some(listed(3, 1)));
    let back = picked_in(&table, &templates, &skins, 3, owners_dress);
    assert_eq!(back, before);
    // Off again: the item under it is back in the slot.
    let off = picked_in(&table, &templates, &skins, 3, [0xe1; 16]);
    assert_eq!(
        (slots::uuid(&off, 3), slots::mark(&off, 3)),
        (listed(3, 1), 0)
    );
}

#[test]
fn a_skins_tag_a_plain_read_kept_stays_over_a_vanilla_pick_and_a_stray_one_goes() {
    let table = with_skin();
    let mut templates = templates();
    templates.extend([Some([0xb1; 16]), Some([0xb2; 16])]);
    // The Blue dress (item 42, place 0) read plain: the jacket it came over holds its name.
    let mut plain = vanilla();
    hold_items(&mut plain, &[0, 0, 42]);
    let after = picked_in(&table, &templates, &plain, 3, listed(3, 1));
    assert_eq!(slots::uuid(&after, 3), listed(3, 1));
    assert_eq!(
        slots::mark(&after, 3),
        0x6000,
        "kept for a read with skins shown"
    );
    // No piece here belongs to item 43, so its name goes.
    hold_items(&mut plain, &[0, 0, 43]);
    let after = picked_in(&table, &templates, &plain, 3, listed(3, 1));
    assert_eq!(slots::mark(&after, 3), 0);
}

#[test]
fn a_skins_worn_piece_is_blue_and_the_owners_of_its_category_the_games() {
    let table = with_skin();
    let mut templates = templates();
    templates.extend([Some([0xb1; 16]), Some([0xb2; 16])]);
    let mut character = wearing(3, 2);
    slots::set_uuid(&mut character, 3, [0xe1; 16]);
    let frame_of = |tile| frame(&table, &character, 3, tile, &Lists, &templates);
    assert_eq!(frame_of([0xe1; 16]), Frame::Blue);
    assert_eq!(frame_of(listed(3, 2)), Frame::Yellow);
    assert_eq!(frame_of(piece(3).1.uuid), Frame::Game);
    assert_eq!(frame_of(listed(3, 1)), Frame::Game);
}
