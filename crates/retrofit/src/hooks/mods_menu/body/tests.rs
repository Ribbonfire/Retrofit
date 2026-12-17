use retrofit_ugc::order::Sort;

use super::*;
use crate::features::Part;
use crate::hooks::mods_menu::catalogue;
use crate::hooks::mods_menu::fixtures::{NOW, failed, ready};
use crate::hooks::mods_menu::layout::body::{
    ART_GRID_LINES, ITEM_ART_GRID_LINES, ROWS, THUMB_GRID_LINES, body_places, row_tag,
};
use crate::hooks::mods_menu::layout::item;
use crate::hooks::mods_menu::layout::list::{Filling, WORKSHOP_SLOTS};
use crate::hooks::mods_menu::scene::{self, Pick, Show};
use crate::hooks::part_switches::Status;
use crate::subscriptions::{Listing, Snapshot};

fn all_on(_: Part) -> Status {
    Status::On
}

/// Item 2 is a community skin.
fn skin(item: u64) -> bool {
    item == 2
}

const SKINS: Option<Skins> = Some(Skins {
    loaded: 5,
    shown: true,
});

/// The body for `choices` over `snapshot` in a view `height` pixels high, with part states from `status`.
fn draw(
    choices: &Choices,
    snapshot: &Snapshot,
    status: impl Fn(Part) -> Status,
    skins: Option<Skins>,
    height: i32,
) -> Body {
    let shown = scene::scene(choices, NOW, status, snapshot, skin);
    let count = match &snapshot.listing {
        Listing::Ready(found) => found.items.len(),
        _ => 0,
    };
    body(
        &body_places(height * 35 / 36, height),
        height,
        &Shown {
            parts: &shown.parts,
            workshop: shown.workshop.as_ref(),
            choices,
            workshop_count: count,
            skins,
            note: shown.parts.note.as_deref(),
            pictures: &ItemPictures::default(),
        },
    )
}

fn searching(query: &str, picked: Option<Pick>) -> Choices {
    Choices {
        query: query.to_owned(),
        picked,
        ..Choices::default()
    }
}

/// The body at 1080p for a search, while the Workshop list is still loading.
fn at_1080(query: &str, picked: Option<Part>, status: impl Fn(Part) -> Status) -> Body {
    draw(
        &searching(query, picked.map(Pick::Part)),
        &Snapshot::default(),
        status,
        SKINS,
        1080,
    )
}

/// The body at 1080p for `choices` over `snapshot`, with every part on.
fn listing(choices: &Choices, snapshot: &Snapshot) -> Body {
    draw(choices, snapshot, all_on, SKINS, 1080)
}

/// The widgets that receive clicks for `target`.
fn clicked(body: &Body, target: Target) -> Vec<usize> {
    (0..body.specs.len())
        .filter(|&index| body.specs[index].takes == Takes::Click(target))
        .collect()
}

/// The single visible widget that receives clicks for `target`.
fn shown_button(body: &Body, target: Target) -> usize {
    let shown: Vec<usize> = clicked(body, target)
        .into_iter()
        .filter(|&index| body.looks[index].visible)
        .collect();
    assert_eq!(shown.len(), 1, "{target:?}");
    shown[0]
}

/// Whether the widget at `index` and all its ancestors are visible.
fn seen(body: &Body, index: usize) -> bool {
    body.looks[index].visible
        && match body.specs[index].parent {
            Parent::Panel => true,
            Parent::Widget(parent) => seen(body, parent),
        }
}

/// The text of each visible TextBox in `parent`, in order.
fn texts_in(body: &Body, parent: Parent) -> Vec<&str> {
    (0..body.specs.len())
        .filter(|&index| {
            let spec = &body.specs[index];
            spec.parent == parent && spec.kind == Kind::TextBox && seen(body, index)
        })
        .filter_map(|index| body.looks[index].text.as_deref())
        .collect()
}

/// The text of every visible widget.
fn texts(body: &Body) -> Vec<&str> {
    (0..body.specs.len())
        .filter(|&index| seen(body, index))
        .filter_map(|index| body.looks[index].text.as_deref())
        .collect()
}

/// The look of the only widget whose text is `text`.
fn with_text<'a>(body: &'a Body, text: &str) -> &'a Look {
    let found: Vec<&Look> = body
        .looks
        .iter()
        .filter(|look| look.text.as_deref() == Some(text))
        .collect();
    assert_eq!(found.len(), 1, "{text}");
    found[0]
}

fn row(body: &Body, index: usize) -> usize {
    clicked(body, Target::Row(index))[0]
}

fn slot(body: &Body, index: usize) -> usize {
    clicked(body, Target::WorkshopRow(index))[0]
}

/// A row's frame: the last four plain widgets created in it.
fn frame_of(body: &Body, row: usize) -> Vec<&Look> {
    let parts: Vec<usize> = (0..body.specs.len())
        .filter(|&index| body.specs[index].parent == Parent::Widget(row))
        .collect();
    parts[parts.len() - 4..]
        .iter()
        .map(|&index| &body.looks[index])
        .collect()
}

/// The card's back: the plain widget in the panel coloured as a card that holds `title`.
fn card_with(body: &Body, title: &str) -> usize {
    (0..body.specs.len())
        .find(|&index| {
            let spec = &body.specs[index];
            spec.parent == Parent::Panel
                && spec.kind == Kind::Widget
                && body.looks[index].colour == Some(CARD)
                && texts_in(body, Parent::Widget(index)).first() == Some(&title)
        })
        .expect("the card")
}

#[test]
fn every_frame_makes_the_same_widgets_whatever_it_shows() {
    let first = at_1080("", None, all_on);
    let waits = |part: Part| match part {
        Part::Optimization => Status::OffAfterRestart,
        Part::Maps => Status::Off,
        _ => Status::On,
    };
    for (query, typed) in [("outfit", true), ("zeppelin", true), ("", false)] {
        let other = at_1080(query, Some(Part::Maps), waits);
        assert_eq!(other.specs, first.specs, "{query} {typed}");
        assert_eq!(other.looks.len(), other.specs.len());
    }
    let mut voted = ready(40);
    voted.votes.insert(2, Some(true));
    let workshop_cases = [
        (Choices::default(), ready(40)),
        (searching("", Some(Pick::Item(2))), voted),
        (
            Choices {
                menu_open: true,
                sort: Sort::Name,
                scroll: 900,
                confirming: Some(3),
                picked: Some(Pick::Item(3)),
                ..Choices::default()
            },
            ready(40),
        ),
        (
            Choices {
                show: Show {
                    retrofit: false,
                    workshop: true,
                },
                ..Choices::default()
            },
            failed(),
        ),
        (searching("mod 1", None), ready(0)),
    ];
    for (choices, snapshot) in &workshop_cases {
        assert_eq!(listing(choices, snapshot).specs, first.specs, "{choices:?}");
    }
    let small = draw(&Choices::default(), &ready(40), all_on, None, 768);
    assert_eq!(small.specs, first.specs, "the same at 768p");
}

#[test]
fn a_widget_is_made_after_its_parent_and_every_click_has_a_way_through_its_parents() {
    let body = listing(&Choices::default(), &ready(3));
    for (index, spec) in body.specs.iter().enumerate() {
        if let Parent::Widget(parent) = spec.parent {
            assert!(parent < index, "{index} in {parent}");
            assert_ne!(body.specs[parent].kind, Kind::TextBox, "{index}");
        }
        if matches!(spec.kind, Kind::TextBox | Kind::EditBox) {
            assert!(spec.text.is_some(), "{index}");
        }
        if spec.text.is_some() && spec.kind == Kind::Button {
            assert!(
                spec.skin != PLAIN_SKIN && spec.skin != CLEAR_SKIN,
                "{index}: words need a skin with a text"
            );
        }
        if let Takes::Click(target) = spec.takes {
            // MyGUI hit-tests a widget's children only if the widget itself takes the mouse.
            let mut parent = spec.parent;
            while let Parent::Widget(index) = parent {
                assert!(
                    matches!(body.specs[index].takes, Takes::Click(_)),
                    "{target:?} is in {index}, which hides it from the mouse"
                );
                parent = body.specs[index].parent;
            }
        }
    }
}

#[test]
fn every_click_lands_on_a_button_and_only_the_search_takes_the_keyboard() {
    let body = at_1080("", None, all_on);
    let mut once = vec![
        Target::Default,
        Target::List,
        Target::Retry,
        Target::SortMenu,
        Target::Menu,
        Target::ShowRetrofit,
        Target::ShowWorkshop,
        Target::OpenWorkshop,
        Target::OpenItem,
        Target::Skins,
    ];
    once.extend((0..ROWS).map(Target::Row));
    once.extend((0..WORKSHOP_SLOTS).map(Target::WorkshopRow));
    once.extend(Sort::ALL.map(Target::SortBy));
    for target in once {
        assert_eq!(clicked(&body, target).len(), 1, "{target:?}");
    }
    for target in [
        Target::On,
        Target::Off,
        Target::Like,
        Target::Dislike,
        Target::Unsubscribe,
    ] {
        assert_eq!(
            clicked(&body, target).len(),
            2,
            "{target:?} stands out or not"
        );
    }
    for (spec, look) in body.specs.iter().zip(&body.looks) {
        match spec.takes {
            Takes::Click(_) => assert_eq!(spec.kind, Kind::Button),
            Takes::Typing => {
                assert_eq!(spec.kind, Kind::EditBox);
                assert_eq!(
                    look.text, None,
                    "nothing is written into what the player types"
                );
            }
            Takes::Nothing => assert_ne!(spec.kind, Kind::Button),
        }
    }
    let typing = body
        .specs
        .iter()
        .filter(|spec| spec.takes == Takes::Typing)
        .count();
    assert_eq!(typing, 1);
}

#[test]
fn rows_the_search_hides_are_hidden_and_the_rows_shown_name_their_parts() {
    let body = at_1080("editor", None, all_on);
    let first = row(&body, 0);
    assert!(body.looks[first].visible);
    assert_eq!(
        texts_in(&body, Parent::Widget(first))[..2],
        [
            "Maps and Editors",
            "Worlds past 64 cells, editor draw distance"
        ]
    );
    for index in 1..ROWS {
        assert!(!body.looks[row(&body, index)].visible, "row {index}");
    }
    with_text(&body, "1 FOUND");
    let all = at_1080("", None, all_on);
    let built_in = texts(&all)
        .iter()
        .filter(|&&text| text == "BUILT IN")
        .count();
    assert_eq!(built_in, 2, "the section's note and the card's tag");
    let list = body_places(1050, 1080).list;
    let top = list
        .sections(Some(ROWS), Some(Filling::Message { retry: false }))
        .retrofit
        .expect("RETROFIT");
    let rows: Vec<[i32; 4]> = (0..ROWS)
        .map(|index| all.looks[row(&all, index)].coord)
        .collect();
    let expected: Vec<[i32; 4]> = (0..ROWS).map(|index| list.row(top, index)).collect();
    assert_eq!(rows, expected);
}

#[test]
fn the_picked_row_is_framed_and_named_in_yellow() {
    let body = at_1080("", Some(Part::Outfit), all_on);
    let picked = row(&body, 1);
    assert_eq!(body.looks[picked].colour, Some(PICKED_ROW));
    assert!(
        frame_of(&body, picked)
            .iter()
            .all(|line| line.visible && line.colour == Some(YELLOW))
    );
    let name = (0..body.specs.len())
        .find(|&index| {
            body.specs[index].parent == Parent::Widget(picked)
                && body.looks[index].text.as_deref() == Some("Outfit")
        })
        .expect("the row's name");
    assert_eq!(body.looks[name].colour, Some(YELLOW));
    let other = row(&body, 0);
    assert_eq!(body.looks[other].colour, Some(ROW));
    assert!(frame_of(&body, other).iter().all(|line| !line.visible));
    let [_, _, width, height] = body.looks[picked].coord;
    let line = body::border(1080);
    let frame: Vec<[i32; 4]> = frame_of(&body, picked)
        .iter()
        .map(|line| line.coord)
        .collect();
    assert_eq!(
        frame,
        [
            [0, 0, width, line],
            [0, height - line, width, line],
            [0, 0, line, height],
            [width - line, 0, line, height]
        ]
    );
}

#[test]
fn a_rows_tag_says_where_its_part_stands_and_grows_with_the_words() {
    let waits = |part: Part| match part {
        Part::Optimization => Status::OffAfterRestart,
        _ => Status::On,
    };
    let body = at_1080("", None, waits);
    let off = with_text(&body, "OFF AFTER RESTART");
    assert_eq!(off.coord, row_tag(17, 1080));
    assert_eq!(off.colour, Some(GREY_TAG));
    let on_tags: Vec<&Look> = body
        .looks
        .iter()
        .filter(|look| look.text.as_deref() == Some("ON") && look.coord == row_tag(2, 1080))
        .collect();
    assert_eq!(on_tags.len(), 2, "the other two parts");
    assert!(on_tags.iter().all(|tag| tag.colour == Some(YELLOW)));
}

#[test]
fn each_part_row_shows_its_picture_and_each_item_row_the_workshop_icon_on_the_grid() {
    let body = listing(&searching("outfit", None), &ready(3));
    let textures: Vec<&str> = (0..body.specs.len())
        .filter(|&index| seen(&body, index))
        .filter_map(|index| body.looks[index].texture.as_deref())
        .collect();
    assert!(
        textures.contains(&"gui_challengemode_unlock_dress.png"),
        "{textures:?}"
    );
    let grids = body
        .looks
        .iter()
        .filter(|look| look.colour == Some(GRID_LINE))
        .count();
    assert_eq!(
        grids,
        (ROWS + WORKSHOP_SLOTS) * THUMB_GRID_LINES + ART_GRID_LINES + ITEM_ART_GRID_LINES,
        "a thumb a row and a slot, and art for each card"
    );
}

#[test]
fn a_rule_stands_between_statistics_and_none_under_the_last() {
    let rules = |body: &Body, title: &str| {
        let back = card_with(body, title);
        (0..body.specs.len())
            .filter(|&index| {
                body.specs[index].parent == Parent::Widget(back)
                    && body.looks[index].colour == Some(LINE_ON_CARD)
                    && body.looks[index].visible
            })
            .count()
    };
    let outfit = |skins| {
        draw(
            &searching("outfit", None),
            &Snapshot::default(),
            all_on,
            skins,
            1080,
        )
    };
    assert_eq!(rules(&outfit(SKINS), "Outfit"), 3, "four statistics");
    assert_eq!(rules(&outfit(None), "Outfit"), 1);
    assert_eq!(
        rules(&at_1080("editor", None, all_on), "Maps and Editors"),
        1
    );
    let item = listing(&searching("", Some(Pick::Item(1))), &ready(3));
    assert_eq!(rules(&item, "Mod 1"), item::STATS - 1);
}

#[test]
fn the_card_shows_the_part_picked_and_hides_while_nothing_matches() {
    let outfit = at_1080("outfit", None, all_on);
    let back = card_with(&outfit, "Outfit");
    assert_eq!(
        texts_in(&outfit, Parent::Widget(back))[..4],
        [
            "Outfit",
            catalogue::subtitle().as_str(),
            "BUILT IN",
            "STATUS"
        ]
    );
    let stats = texts_in(&outfit, Parent::Widget(back));
    assert!(stats.contains(&"SKINS LOADED") && stats.contains(&"COMMUNITY SKINS"));
    assert_eq!(with_text(&outfit, "5").colour, Some(YELLOW));
    let unknown = draw(
        &searching("outfit", None),
        &Snapshot::default(),
        all_on,
        None,
        1080,
    );
    assert!(
        !texts_in(&unknown, Parent::Widget(back)).contains(&"SKINS LOADED"),
        "no count without the table"
    );
    let maps = at_1080("editor", None, all_on);
    assert!(
        !texts_in(&maps, Parent::Widget(back)).contains(&"SKINS LOADED"),
        "Outfit's alone"
    );
    assert!(texts_in(&maps, Parent::Widget(back)).contains(&"Worlds past 64 cells a side"));
    let nothing = at_1080("zeppelin", None, all_on);
    assert!(!nothing.looks[back].visible);
    for target in [Target::On, Target::Off] {
        assert!(
            clicked(&nothing, target)
                .iter()
                .all(|&index| !nothing.looks[index].visible)
        );
    }
}

#[test]
fn the_outfit_cards_skins_tag_says_whether_they_are_shown_and_stands_on_no_other_card() {
    let tag = |body: &Body| {
        let button = clicked(body, Target::Skins)[0];
        let words = texts_in(body, Parent::Widget(button));
        (
            body.looks[button].visible,
            words.first().map(|word| word.to_string()),
        )
    };
    let shown = at_1080("outfit", None, all_on);
    assert_eq!(tag(&shown), (true, Some("SHOWN".to_owned())));
    assert_eq!(
        shown.looks[clicked(&shown, Target::Skins)[0]].colour,
        Some(YELLOW)
    );
    let hidden = draw(
        &searching("outfit", None),
        &Snapshot::default(),
        all_on,
        Some(Skins {
            loaded: 5,
            shown: false,
        }),
        1080,
    );
    assert_eq!(tag(&hidden), (true, Some("HIDDEN".to_owned())));
    assert!(!tag(&at_1080("editor", None, all_on)).0);
    let places = body_places(1050, 1080).card;
    let button = clicked(&shown, Target::Skins)[0];
    let [left, top, width, height] = shown.looks[button].coord;
    let [card_left, ..] = places.card;
    let [line_left, line_top, line_width, line_height] = places.stats[3];
    assert!(left >= card_left + line_left && left + width <= card_left + line_left + line_width);
    assert!(
        top >= line_top && top + height <= line_top + line_height,
        "on its statistic's line"
    );
}

#[test]
fn on_and_off_stand_out_for_what_is_set() {
    let shown = |body: &Body, target: Target| body.specs[shown_button(body, target)].skin;
    let on = at_1080("", None, all_on);
    assert_eq!(shown(&on, Target::On), ACTIVE_BUTTON_SKIN);
    assert_eq!(shown(&on, Target::Off), IDLE_BUTTON_SKIN);
    let set_off = |_: Part| Status::OffAfterRestart;
    let off = at_1080("", None, set_off);
    assert_eq!(shown(&off, Target::On), IDLE_BUTTON_SKIN);
    assert_eq!(shown(&off, Target::Off), ACTIVE_BUTTON_SKIN);
    let [card_left, _, card_width, _] = body_places(1050, 1080).card.card;
    for index in clicked(&on, Target::On)
        .into_iter()
        .chain(clicked(&on, Target::Off))
    {
        let [left, _, width, _] = on.looks[index].coord;
        assert!(
            left >= card_left && left + width <= card_left + card_width,
            "in the card"
        );
    }
}

#[test]
fn the_hint_shows_while_the_search_is_empty_and_the_frame_turns_yellow_with_text() {
    let empty = at_1080("", None, all_on);
    assert!(with_text(&empty, "Search").visible);
    assert_eq!(empty.looks[0].colour, Some(SEARCH_EDGE));
    let typed = at_1080("out", None, all_on);
    assert!(!with_text(&typed, "Search").visible);
    assert_eq!(typed.looks[0].colour, Some(YELLOW));
}

#[test]
fn the_foot_says_its_note_in_lines_that_fit_and_only_while_there_is_one() {
    let calm = at_1080("", None, all_on);
    let alert = |body: &Body| {
        body.looks
            .iter()
            .find(|look| look.texture.as_deref() == Some(ALERT_ICON))
            .expect("the alert icon")
            .visible
    };
    assert!(!alert(&calm));
    let waits = |part: Part| match part {
        Part::Maps => Status::OnAfterRestart,
        _ => Status::On,
    };
    let due = at_1080("", None, waits);
    assert!(alert(&due));
    assert!(with_text(&due, "Maps and Editors turns on after a restart.").visible);
    assert!(with_text(&due, "DEFAULT").visible);
    let choices = Choices::default();
    let scene = scene::scene(&choices, NOW, all_on, &Snapshot::default(), skin);
    let long = "The unsubscribe did not go through: Steam answered that the item is not one you are subscribed to now";
    let noted = body(
        &body_places(1050, 1080),
        1080,
        &Shown {
            parts: &scene.parts,
            workshop: scene.workshop.as_ref(),
            choices: &choices,
            workshop_count: 0,
            skins: None,
            note: Some(long),
            pictures: &ItemPictures::default(),
        },
    );
    let lines = texts(&noted)
        .into_iter()
        .find(|text| text.starts_with("The unsubscribe"))
        .expect("the note")
        .lines()
        .map(str::len)
        .collect::<Vec<_>>();
    assert!(
        lines.len() <= 3 && lines.iter().all(|&line| line <= 44),
        "{lines:?}"
    );
}

#[test]
fn the_workshop_section_fills_a_slot_a_row_in_sight_and_hides_the_rest() {
    let body = listing(&Choices::default(), &ready(3));
    for index in 0..3 {
        let slot = slot(&body, index);
        assert!(body.looks[slot].visible, "slot {index}");
        let title = format!("Mod {}", index + 1);
        assert_eq!(texts_in(&body, Parent::Widget(slot))[0], title);
    }
    for index in 3..WORKSHOP_SLOTS {
        assert!(!body.looks[slot(&body, index)].visible, "slot {index}");
    }
    assert!(texts(&body).contains(&"3 SUBSCRIBED | NEWEST SUBSCRIPTIONS FIRST"));
    assert_eq!(
        texts_in(&body, Parent::Widget(slot(&body, 0)))[1],
        "By: Kestrel"
    );
    let skin_tag = (0..body.specs.len()).find(|&index| {
        body.specs[index].parent == Parent::Widget(slot(&body, 1))
            && body.looks[index].text.as_deref() == Some("SKIN")
    });
    assert!(
        body.looks[skin_tag.expect("the tag")].visible,
        "item 2 is a skin's"
    );
    let no_tag = (0..body.specs.len()).find(|&index| {
        body.specs[index].parent == Parent::Widget(slot(&body, 0))
            && body.looks[index].text.as_deref() == Some("SKIN")
    });
    assert!(!body.looks[no_tag.expect("the tag")].visible);
}

#[test]
fn a_scrolled_list_moves_every_row_up_and_its_slots_show_the_rows_now_in_sight() {
    let top = listing(&Choices::default(), &ready(40));
    let scrolled = listing(
        &Choices {
            scroll: 900,
            ..Choices::default()
        },
        &ready(40),
    );
    let first_part = |body: &Body| body.looks[row(body, 0)].coord[1];
    assert_eq!(first_part(&top) - first_part(&scrolled), 900);
    let list = body_places(1050, 1080).list;
    let sections = list.sections(Some(ROWS), Some(Filling::Rows(40)));
    let (first, _) = list.rows_in_sight(sections.workshop.expect("WORKSHOP"), 40, 900);
    let slot0 = slot(&scrolled, 0);
    let title = format!("Mod {}", first + 1);
    assert_eq!(texts_in(&scrolled, Parent::Widget(slot0))[0], title);
    assert_eq!(
        scrolled.looks[slot0].coord,
        {
            let [left, row_top, width, height] =
                list.row(sections.workshop.expect("WORKSHOP"), first);
            [left, row_top - 900, width, height]
        },
        "in the clip, up by the scroll"
    );
    let thumb = |body: &Body| {
        let track = clicked(body, Target::Track)[0];
        let (track, thumb) = (&body.looks[track], &body.looks[track + 1]);
        assert_eq!(track.coord, list.track);
        assert_eq!(track.visible, thumb.visible);
        assert_eq!(
            (thumb.colour, thumb.coord[2]),
            (Some(YELLOW), list.track[2])
        );
        (thumb.visible, thumb.coord[1])
    };
    let (shown, at_top) = thumb(&top);
    let (_, lower) = thumb(&scrolled);
    assert!(shown && lower > at_top, "the thumb follows the scroll");
    let short = listing(&Choices::default(), &ready(1));
    assert!(!thumb(&short).0, "no thumb while everything fits");
}

#[test]
fn a_section_with_no_rows_says_why_and_offers_retry_only_after_a_failure() {
    let reading = listing(&Choices::default(), &Snapshot::default());
    assert!(texts(&reading).contains(&"Reading your subscriptions from Steam..."));
    assert!(!reading.looks[shown_button_or_hidden(&reading, Target::Retry)].visible);
    let offline = listing(&Choices::default(), &failed());
    assert!(texts(&offline).contains(&"Steam gave no list: timed out"));
    assert!(texts(&offline).contains(&"OFFLINE"));
    shown_button(&offline, Target::Retry);
}

fn shown_button_or_hidden(body: &Body, target: Target) -> usize {
    clicked(body, target)[0]
}

#[test]
fn a_hidden_section_takes_no_room_and_its_widgets_are_hidden() {
    let workshop_only = listing(
        &Choices {
            show: Show {
                retrofit: false,
                workshop: true,
            },
            ..Choices::default()
        },
        &ready(3),
    );
    assert!(!texts(&workshop_only).contains(&"RETROFIT"));
    assert!((0..ROWS).all(|index| !workshop_only.looks[row(&workshop_only, index)].visible));
    let list = body_places(1050, 1080).list;
    let workshop_top = list
        .sections(None, Some(Filling::Rows(3)))
        .workshop
        .expect("WORKSHOP");
    assert_eq!(
        workshop_only.looks[slot(&workshop_only, 0)].coord,
        list.row(workshop_top, 0),
        "WORKSHOP at the list's top"
    );
    let retrofit_only = listing(
        &Choices {
            show: Show {
                retrofit: true,
                workshop: false,
            },
            ..Choices::default()
        },
        &ready(3),
    );
    let workshops = texts(&retrofit_only)
        .into_iter()
        .filter(|&text| text == "WORKSHOP")
        .count();
    assert_eq!(
        workshops, 1,
        "the header's button alone, not the section's title"
    );
    assert!(!retrofit_only.looks[slot(&retrofit_only, 0)].visible);
}

#[test]
fn an_items_card_shows_its_words_tags_and_statistics_and_hides_the_parts() {
    let body = listing(&searching("", Some(Pick::Item(2))), &ready(3));
    let back = card_with(&body, "Mod 2");
    let words = texts_in(&body, Parent::Widget(back));
    assert_eq!(
        words[1], "By: 1002",
        "an author Steam did not name, by Steam ID"
    );
    assert_eq!(&words[2..4], ["SKIN", "WORKSHOP"]);
    for label in ["SUBSCRIBED", "UPDATED", "SIZE", "SUBSCRIBERS", "RATING"] {
        assert!(words.contains(&label), "{label}");
    }
    let workshop_tag = (0..body.specs.len())
        .find(|&index| {
            body.specs[index].parent == Parent::Widget(back)
                && body.looks[index].text.as_deref() == Some("WORKSHOP")
        })
        .expect("the tag");
    assert_eq!(
        body.looks[workshop_tag].coord,
        item::workshop_tag(true, 1080)
    );
    assert!(!texts(&body).contains(&"STATUS"), "no part's card");
    for target in [Target::On, Target::Off] {
        assert!(
            clicked(&body, target)
                .iter()
                .all(|&index| !body.looks[index].visible)
        );
    }
    shown_button(&body, Target::OpenItem);
    assert_eq!(
        body.specs[shown_button(&body, Target::OpenItem)].skin,
        PRIMARY_BUTTON_SKIN
    );
    let plain = listing(&searching("", Some(Pick::Item(1))), &ready(3));
    let back = card_with(&plain, "Mod 1");
    let words = texts_in(&plain, Parent::Widget(back));
    assert_eq!(&words[1..3], ["By: Kestrel", "WORKSHOP"], "no SKIN tag");
}

#[test]
fn the_players_vote_stands_out_and_unsubscribe_turns_to_its_confirmation() {
    let skin_of = |body: &Body, target: Target| body.specs[shown_button(body, target)].skin;
    let mut liked = ready(3);
    liked.votes.insert(1, Some(true));
    let body = listing(&searching("", Some(Pick::Item(1))), &liked);
    assert_eq!(skin_of(&body, Target::Like), ACTIVE_BUTTON_SKIN);
    assert_eq!(skin_of(&body, Target::Dislike), IDLE_BUTTON_SKIN);
    let unknown = listing(&searching("", Some(Pick::Item(1))), &ready(3));
    assert_eq!(skin_of(&unknown, Target::Like), IDLE_BUTTON_SKIN);
    assert_eq!(skin_of(&unknown, Target::Dislike), IDLE_BUTTON_SKIN);
    let unsubscribe = shown_button(&unknown, Target::Unsubscribe);
    assert_eq!(
        unknown.looks[unsubscribe].text.as_deref(),
        Some("UNSUBSCRIBE")
    );
    let confirming = listing(
        &Choices {
            picked: Some(Pick::Item(1)),
            confirming: Some(1),
            ..Choices::default()
        },
        &ready(3),
    );
    let button = shown_button(&confirming, Target::Unsubscribe);
    assert_eq!(confirming.specs[button].skin, ACTIVE_BUTTON_SKIN);
    assert_eq!(
        confirming.looks[button].text.as_deref(),
        Some("CONFIRM UNSUBSCRIBE")
    );
}

#[test]
fn the_menu_shows_while_open_with_the_sections_ticked_and_the_order_in_use_yellow() {
    let closed = listing(&Choices::default(), &ready(7));
    assert!(!closed.looks[clicked(&closed, Target::Menu)[0]].visible);
    let open = listing(
        &Choices {
            menu_open: true,
            sort: Sort::TopRated,
            show: Show {
                retrofit: true,
                workshop: false,
            },
            ..Choices::default()
        },
        &ready(7),
    );
    let menu = shown_button(&open, Target::Menu);
    let menu_texts = texts_in(&open, Parent::Widget(menu));
    assert_eq!(menu_texts, ["SHOW", "SORT WORKSHOP BY"]);
    let words = |target: Target| texts_in(&open, Parent::Widget(clicked(&open, target)[0]));
    assert_eq!(words(Target::ShowRetrofit), ["RETROFIT", "3"]);
    assert_eq!(
        words(Target::ShowWorkshop),
        ["WORKSHOP", "7"],
        "counted while hidden"
    );
    let ticks: Vec<bool> = [Target::ShowRetrofit, Target::ShowWorkshop]
        .map(|target| {
            let choice = clicked(&open, target)[0];
            (0..open.specs.len()).any(|index| {
                open.specs[index].parent == Parent::Widget(choice)
                    && open.looks[index].texture.as_deref() == Some(TICK_ICON)
                    && open.looks[index].visible
            })
        })
        .to_vec();
    assert_eq!(ticks, [true, false]);
    let top_rated = with_text(&open, "Top rated");
    assert_eq!(top_rated.colour, Some(YELLOW));
    assert_eq!(with_text(&open, "Name A-Z").colour, Some(WHITE));
    assert!(
        menu > clicked(&open, Target::List)[0],
        "made after the list, over it"
    );
    let overlapping: Vec<usize> = (0..open.specs.len())
        .filter(|&index| open.specs[index].overlaps)
        .collect();
    assert_eq!(overlapping, [menu], "over the list's texts too");
    let frame = |target: Target| {
        let choice = clicked(&open, target)[0];
        let lines = &open.looks[choice + 1..choice + 5];
        assert!(lines.iter().all(|line| line.colour == lines[0].colour));
        lines[0].colour
    };
    assert_eq!(frame(Target::SortBy(Sort::TopRated)), Some(YELLOW));
    assert_eq!(frame(Target::SortBy(Sort::Name)), Some(OUTLINE));
    assert_eq!(frame(Target::ShowRetrofit), Some(YELLOW));
    assert_eq!(frame(Target::ShowWorkshop), Some(OUTLINE));
}

#[test]
fn the_sort_button_turns_yellow_while_its_menu_is_open_and_carries_a_dot_while_the_list_is_narrowed()
 {
    let parts_of = |body: &Body| {
        let button = clicked(body, Target::SortMenu)[0];
        (0..body.specs.len())
            .filter(|&index| body.specs[index].parent == Parent::Widget(button))
            .map(|index| (body.looks[index].colour, body.looks[index].visible))
            .collect::<Vec<_>>()
    };
    let calm = parts_of(&listing(&Choices::default(), &ready(3)));
    assert!(calm[..6].iter().all(|&(colour, _)| colour == Some(WHITE)));
    assert!(!calm[6].1, "no dot");
    let open = parts_of(&listing(
        &Choices {
            menu_open: true,
            sort: Sort::Name,
            ..Choices::default()
        },
        &ready(3),
    ));
    assert!(open[..6].iter().all(|&(colour, _)| colour == Some(YELLOW)));
    assert!(open[6].1, "sorted other than first");
}

/// The two images in the grid inside `parent`: the Workshop icon and the preview above it.
fn item_images(body: &Body, parent: usize) -> [&Look; 2] {
    let images: Vec<usize> = (0..body.specs.len())
        .filter(|&index| {
            let Parent::Widget(grid) = body.specs[index].parent else {
                return false;
            };
            body.specs[index].kind == Kind::ImageBox
                && body.specs[grid].parent == Parent::Widget(parent)
        })
        .collect();
    let [icon, preview] = images[..] else {
        panic!("{} images", images.len());
    };
    [&body.looks[icon], &body.looks[preview]]
}

#[test]
fn a_ready_preview_fills_its_frame_in_the_icons_place_and_the_icon_stays_without_one() {
    let choices = Choices {
        slots: std::array::from_fn(|slot| (slot < 2).then_some(slot as u64 + 1)),
        ..searching("", Some(Pick::Item(1)))
    };
    let places = body_places(1050, 1080);
    let draw = |pictures: &ItemPictures| {
        let shown = scene::scene(&choices, NOW, all_on, &ready(2), skin);
        body(
            &places,
            1080,
            &Shown {
                parts: &shown.parts,
                workshop: shown.workshop.as_ref(),
                choices: &choices,
                workshop_count: 2,
                skins: SKINS,
                note: None,
                pictures,
            },
        )
    };
    let mut pictures = ItemPictures::default();
    let without = draw(&pictures);
    pictures.art = Some("art".to_owned());
    pictures.thumbs[0] = Some("picked".to_owned());
    pictures.thumbs[1] = Some("thumb".to_owned());
    let with = draw(&pictures);
    assert_eq!(with.specs, without.specs);

    let [.., art_width, art_height] = item::card_places(places.card.card[2], 1080).art;
    let [.., thumb_width, thumb_height] = places.row.thumb;
    let art = [0, 0, art_width, art_height];
    let thumb = [0, 0, thumb_width, thumb_height];
    let in_frame = [2, 2, thumb_width - 2, thumb_height - 4];
    for (body, widget, picture, coord) in [
        (&without, card_with(&without, "Mod 1"), None, art),
        (&without, slot(&without, 1), None, thumb),
        (&with, card_with(&with, "Mod 1"), Some("art"), art),
        (&with, slot(&with, 0), Some("picked"), in_frame),
        (&with, slot(&with, 1), Some("thumb"), thumb),
    ] {
        let [icon, preview] = item_images(body, widget);
        assert_eq!(icon.texture.as_deref(), Some(WORKSHOP_ICON));
        assert_eq!(icon.visible, picture.is_none());
        assert_eq!(preview.visible, picture.is_some());
        assert_eq!(preview.texture.as_deref(), picture);
        assert_eq!(preview.coord, coord);
    }
}
