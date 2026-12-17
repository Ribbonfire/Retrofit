//! A part's card: picture, name and tag, status, description and includes, the ON and OFF buttons, and on the Outfit
//! card the number of community skins loaded, with a COMMUNITY SKINS tag that shows or hides them.

use super::super::catalogue;
use super::super::layout::body::{self, BodyPlaces, CardPlaces, INCLUDES, MOST_STATS};
use super::super::view::{self, Target, View};
use super::{
    Body, CARD, DESCRIPTION, GREY_TAG, INCLUDE, LABEL, LABEL_FONT, LEFT, LEFT_TOP, LINE_ON_CARD,
    Look, MUTED, OUTLINE, PLAIN_SKIN, Parent, RIGHT, SWITCH_FONT, Skins, TAG_FONT, TEXT_FONT,
    TICK_ICON, TITLE_FONT, Tag, WHITE, YELLOW, in_card, inside,
};
use crate::features::Part;
use crate::hooks::part_switches::Status;

const BUILT_IN: &str = "BUILT IN";
const INCLUDES_TITLE: &str = "INCLUDES";
/// When a part switch takes effect: parts install their hooks only while the game starts.
const CHANGES_APPLY: &str = "After restart";
const SKINS_SHOWN: &str = "SHOWN";
const SKINS_HIDDEN: &str = "HIDDEN";

pub(super) fn card(
    body: &mut Body,
    places: &BodyPlaces,
    height: i32,
    view: &View,
    skins: Option<Skins>,
) {
    let card = view.card;
    let shown = card.is_some();
    let part = card.map_or(Part::Optimization, |card| card.part);
    let entry = catalogue::entry(part);
    let status = card.map_or(Status::On, |card| card.status);
    let places = &places.card;
    let back = Parent::Widget(body.fill(
        Parent::Panel,
        Look::at(places.card).colour(CARD).shown(shown),
    ));
    let [_, _, art_width, art_height] = places.art;
    let picture = body::picture_places(
        [0, 0, art_width, art_height],
        places.art_pad,
        &entry.picture,
    );
    body.picture(
        back,
        places.art,
        &body::art_grid(height),
        picture,
        entry.picture.texture,
    );
    body.label(
        back,
        TITLE_FONT,
        LEFT,
        Look::at(places.title).colour(WHITE).text(entry.name),
    );
    body.label(
        back,
        TEXT_FONT,
        LEFT,
        Look::at(places.subtitle)
            .colour(MUTED)
            .text(catalogue::subtitle()),
    );
    body.tag(back, &Tag::new(places.tag, height, BUILT_IN, false, CARD));
    let outfit_skins = skins.filter(|_| part == Part::Outfit);
    let mut stats = vec![
        ("STATUS", view::status_text(status).to_owned(), YELLOW),
        ("CHANGES APPLY", CHANGES_APPLY.to_owned(), WHITE),
    ];
    if let Some(skins) = outfit_skins {
        stats.push(("SKINS LOADED", skins.loaded.to_string(), YELLOW));
        // The value is drawn by the clickable tag below.
        stats.push(("COMMUNITY SKINS", String::new(), WHITE));
    }
    for index in 0..MOST_STATS {
        let stat = stats.get(index);
        let coord = places.stats[index];
        let [left, top, width, stat_height] = coord;
        let (label, value, ink) = stat.cloned().unwrap_or(("", String::new(), WHITE));
        let has = stat.is_some();
        body.label(
            back,
            LABEL_FONT,
            LEFT,
            Look::at(coord).colour(LABEL).text(label).shown(has),
        );
        body.label(
            back,
            LABEL_FONT,
            RIGHT,
            Look::at(coord).colour(ink).text(value).shown(has),
        );
        let rule = [left, top + stat_height - 1, width, 1];
        body.fill(
            back,
            Look::at(rule)
                .colour(LINE_ON_CARD)
                .shown(index + 1 < stats.len()),
        );
    }
    let text = body::text_places(height, stats.len());
    let description =
        entry.description[..entry.description.len().min(body::DESCRIPTION_LINES)].join("\n");
    body.label(
        back,
        TEXT_FONT,
        LEFT_TOP,
        Look::at(text.description)
            .colour(DESCRIPTION)
            .text(description),
    );
    body.label(
        back,
        LABEL_FONT,
        LEFT,
        Look::at(text.includes_title)
            .colour(LABEL)
            .text(INCLUDES_TITLE),
    );
    for index in 0..INCLUDES {
        let include = entry.includes.get(index).copied();
        let has = include.is_some();
        body.image(
            back,
            Look::at(text.ticks[index]).texture(TICK_ICON).shown(has),
        );
        body.label(
            back,
            TEXT_FONT,
            LEFT,
            Look::at(text.includes[index])
                .colour(INCLUDE)
                .text(include.unwrap_or_default())
                .shown(has),
        );
    }
    skins_tag(
        body,
        places,
        height,
        shown.then_some(outfit_skins).flatten(),
    );
    switches(body, places, shown, view::is_set_on(status));
}

/// The COMMUNITY SKINS tag, a Button reading SHOWN in yellow or HIDDEN in grey. Only on the Outfit card.
fn skins_tag(body: &mut Body, places: &CardPlaces, height: i32, skins: Option<Skins>) {
    let skins_shown = skins.is_some_and(|skins| skins.shown);
    let edge = if skins_shown { YELLOW } else { OUTLINE };
    let coord = in_card(places.card, places.skins_tag);
    let tag = Parent::Widget(body.button(
        Parent::Panel,
        PLAIN_SKIN,
        None,
        Target::Skins,
        Look::at(coord).colour(edge).shown(skins.is_some()),
    ));
    let [_, _, width, tag_height] = coord;
    let inside = inside(coord, body::border(height));
    body.fill(tag, Look::at(inside).colour(CARD));
    body.label(
        tag,
        TAG_FONT,
        super::CENTRE,
        Look::at([0, 0, width, tag_height])
            .colour(if skins_shown { YELLOW } else { GREY_TAG })
            .text(if skins_shown {
                SKINS_SHOWN
            } else {
                SKINS_HIDDEN
            }),
    );
}

/// ON and OFF, with the current setting highlighted.
fn switches(body: &mut Body, places: &CardPlaces, shown: bool, on: bool) {
    for (target, coord, words, set) in [
        (Target::On, places.on, "ON", on),
        (Target::Off, places.off, "OFF", !on),
    ] {
        body.pair(
            SWITCH_FONT,
            target,
            in_card(places.card, coord),
            [words, words],
            shown.then_some(set),
        );
    }
}
