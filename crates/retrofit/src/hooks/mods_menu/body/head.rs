//! The row under the panel header: the search box, the show/sort button drawn as three sliders, and the WORKSHOP
//! button with the Workshop icon.

use retrofit_ugc::order::Sort;

use super::super::layout::body::{self, BodyPlaces};
use super::super::scene::{Choices, Show};
use super::super::view::Target;
use super::{
    Body, EDIT_SKIN, HINT, IDLE_BUTTON_SKIN, Kind, LEFT, Look, NAME_FONT, Parent, SEARCH_EDGE,
    SEARCH_FILL, SEARCH_ICON, Spec, TEXT_FONT, Takes, WHITE, WORKSHOP_ICON, YELLOW, inside, plain,
};

const SEARCH_HINT: &str = "Search";
const WORKSHOP_TEXT: &str = "WORKSHOP";

pub(super) fn head(body: &mut Body, places: &BodyPlaces, height: i32, choices: &Choices) {
    search(body, places, height, !choices.query.is_empty());
    sort_button(body, places, choices);
    let workshop = Parent::Widget(body.button(
        Parent::Panel,
        IDLE_BUTTON_SKIN,
        None,
        Target::OpenWorkshop,
        Look::at(places.workshop),
    ));
    body.image(
        workshop,
        Look::at(places.workshop_icon).texture(WORKSHOP_ICON),
    );
    body.label(
        workshop,
        NAME_FONT,
        LEFT,
        Look::at(places.workshop_words)
            .colour(WHITE)
            .text(WORKSHOP_TEXT),
    );
}

fn search(body: &mut Body, places: &BodyPlaces, view_height: i32, typed: bool) {
    let edge = if typed { YELLOW } else { SEARCH_EDGE };
    let frame = body.fill(Parent::Panel, Look::at(places.search).colour(edge));
    let inside = inside(places.search, body::border(view_height));
    body.fill(Parent::Widget(frame), Look::at(inside).colour(SEARCH_FILL));
    body.image(
        Parent::Panel,
        Look::at(places.search_icon).texture(SEARCH_ICON),
    );
    body.label(
        Parent::Panel,
        TEXT_FONT,
        LEFT,
        Look::at(places.search_text)
            .colour(HINT)
            .text(SEARCH_HINT)
            .shown(!typed),
    );
    body.add(
        Spec {
            kind: Kind::EditBox,
            text: Some((TEXT_FONT, LEFT)),
            takes: Takes::Typing,
            ..plain(EDIT_SKIN, Parent::Panel)
        },
        Look::at(places.search_text),
    );
}

/// Three slider lines with knobs, yellow while the menu is open, plus a dot while a section is hidden or the order is
/// not the default.
fn sort_button(body: &mut Body, places: &BodyPlaces, choices: &Choices) {
    let button = Parent::Widget(body.button(
        Parent::Panel,
        IDLE_BUTTON_SKIN,
        None,
        Target::SortMenu,
        Look::at(places.sort),
    ));
    let ink = if choices.menu_open { YELLOW } else { WHITE };
    for line in places.sort_lines {
        body.fill(button, Look::at(line).colour(ink));
    }
    for knob in places.sort_knobs {
        body.fill(button, Look::at(knob).colour(ink));
    }
    let narrowed = choices.show != Show::default() || choices.sort != Sort::default();
    body.fill(
        button,
        Look::at(places.sort_dot).colour(YELLOW).shown(narrowed),
    );
}
