use super::*;
use crate::hooks::mods_menu::fixtures::{NOW, ready};

fn all_on(_: Part) -> Status {
    Status::On
}

fn no_skins(_: u64) -> bool {
    false
}

fn picking(picked: Option<Pick>) -> Choices {
    Choices {
        picked,
        ..Choices::default()
    }
}

fn item_card(scene: &Scene) -> Option<u64> {
    scene
        .workshop
        .as_ref()?
        .card
        .as_ref()
        .map(|card| card.card.id)
}

#[test]
fn an_item_picked_and_found_takes_the_card_from_every_part() {
    let shown = scene(
        &picking(Some(Pick::Item(2))),
        NOW,
        all_on,
        &ready(3),
        no_skins,
    );
    assert_eq!(shown.picked, Some(Pick::Item(2)));
    assert_eq!(item_card(&shown), Some(2));
    assert_eq!(shown.parts.card, None);
    assert_eq!(shown.parts.rows.len(), Part::ALL.len());
    assert!(shown.parts.rows.iter().all(|row| !row.picked));
}

#[test]
fn a_part_picked_keeps_the_card_and_no_item_row_is_picked() {
    let shown = scene(
        &picking(Some(Pick::Part(Part::Maps))),
        NOW,
        all_on,
        &ready(3),
        no_skins,
    );
    assert_eq!(shown.picked, Some(Pick::Part(Part::Maps)));
    assert_eq!(item_card(&shown), None);
    let workshop = shown.workshop.expect("the section");
    assert!(workshop.rows.iter().all(|row| !row.picked));
}

#[test]
fn an_item_gone_or_searched_away_gives_the_card_to_the_first_part_shown() {
    let gone = scene(
        &picking(Some(Pick::Item(9))),
        NOW,
        all_on,
        &ready(3),
        no_skins,
    );
    assert_eq!(gone.picked, Some(Pick::Part(Part::ALL[0])));
    let searched = Choices {
        query: "  OUTFIT ".to_owned(),
        ..picking(Some(Pick::Item(1)))
    };
    let shown = scene(&searched, NOW, all_on, &ready(3), no_skins);
    assert_eq!(shown.picked, Some(Pick::Part(Part::Outfit)));
    assert_eq!(shown.workshop.expect("the section").rows.len(), 0);
}

#[test]
fn with_no_part_shown_the_first_item_takes_the_card() {
    let workshop_only = Choices {
        show: Show {
            retrofit: false,
            workshop: true,
        },
        ..picking(Some(Pick::Part(Part::Maps)))
    };
    let shown = scene(&workshop_only, NOW, all_on, &ready(3), no_skins);
    assert!(shown.parts.rows.is_empty() && shown.parts.card.is_none());
    assert_eq!(shown.picked, Some(Pick::Item(1)));
    assert_eq!(item_card(&shown), Some(1));
    let searched = Choices {
        query: "mod 3".to_owned(),
        ..Choices::default()
    };
    let shown = scene(&searched, NOW, all_on, &ready(3), no_skins);
    assert_eq!(shown.picked, Some(Pick::Item(3)), "no part holds the words");
}

#[test]
fn a_hidden_workshop_section_has_no_view_and_nothing_shown_picks_nothing() {
    let retrofit_only = Choices {
        show: Show {
            retrofit: true,
            workshop: false,
        },
        ..picking(Some(Pick::Item(1)))
    };
    let shown = scene(&retrofit_only, NOW, all_on, &ready(3), no_skins);
    assert_eq!(shown.workshop, None);
    assert_eq!(shown.picked, Some(Pick::Part(Part::ALL[0])));
    let nothing = Choices {
        query: "zeppelin".to_owned(),
        ..Choices::default()
    };
    assert_eq!(
        scene(&nothing, NOW, all_on, &ready(3), no_skins).picked,
        None
    );
    assert_eq!(
        scene(&nothing, NOW, all_on, &Snapshot::default(), no_skins).picked,
        None
    );
}

#[test]
fn a_section_is_hidden_only_while_the_other_is_shown() {
    let both = Show::default();
    let workshop = both.toggled(true);
    assert_eq!(
        workshop,
        Show {
            retrofit: false,
            workshop: true
        }
    );
    assert_eq!(workshop.toggled(false), workshop, "never neither");
    assert_eq!(workshop.toggled(true), both);
    assert_eq!(both.toggled(false).toggled(true), both.toggled(false));
}

#[test]
fn a_new_panel_keeps_only_the_sections_and_the_order() {
    let used = Choices {
        query: "mod".to_owned(),
        picked: Some(Pick::Item(4)),
        show: Show {
            retrofit: false,
            workshop: true,
        },
        sort: Sort::Name,
        menu_open: true,
        confirming: Some(4),
        confirm_in: 0.5,
        scroll: 300,
        grab: Some(Grab {
            gesture: 1,
            scroll: 200,
        }),
        slots: [Some(4); WORKSHOP_SLOTS],
    };
    let fresh = used.for_new_panel();
    assert_eq!(
        fresh,
        Choices {
            show: used.show,
            sort: Sort::Name,
            ..Choices::default()
        }
    );
}
