//! The show/sort menu, which opens below the search, over the list. It lists the two sections, each ticked while shown
//! and with its row count, and the WORKSHOP section's five sort orders, with the current one in yellow.
//!
//! The menu is itself a Button, so a click between its choices does not reach whatever is behind it, and MyGUI routes
//! clicks to its choices. It is marked as overlapping the panel; otherwise the list's text would show through it.

use retrofit_ugc::order::Sort;

use super::super::layout::body::border;
use super::super::layout::menu::{self, MenuPlaces};
use super::super::view::Target;
use super::{
    Body, FOOT, LABEL, LABEL_FONT, LEFT, Look, NAME_FONT, OUTLINE, PICKED_ROW, PLAIN_SKIN, Parent,
    RIGHT, ROW, Shown, TICK_ICON, WHITE, YELLOW,
};
use crate::features::Part;

const SHOW_TITLE: &str = "SHOW";
const SORT_TITLE: &str = "SORT WORKSHOP BY";

pub(super) fn menu(body: &mut Body, height: i32, shown: &Shown<'_>) {
    let places = menu::menu_places(height);
    let choices = shown.choices;
    let back = body.button(
        Parent::Panel,
        PLAIN_SKIN,
        None,
        Target::Menu,
        Look::at(places.menu).colour(FOOT).shown(choices.menu_open),
    );
    body.specs[back].overlaps = true;
    let back = Parent::Widget(back);
    let [_, _, width, tall] = places.menu;
    body.frame(
        back,
        [0, 0, width, tall],
        border(height),
        &Look::at([0; 4]).colour(YELLOW),
    );
    body.label(
        back,
        LABEL_FONT,
        LEFT,
        Look::at(places.show_title).colour(LABEL).text(SHOW_TITLE),
    );
    let sections = [
        (
            Target::ShowRetrofit,
            "RETROFIT",
            Part::ALL.len(),
            choices.show.retrofit,
        ),
        (
            Target::ShowWorkshop,
            "WORKSHOP",
            shown.workshop_count,
            choices.show.workshop,
        ),
    ];
    for ((target, words, count, on), coord) in sections.into_iter().zip(places.show) {
        let choice = choice(body, back, height, coord, target, on);
        show_choice(body, choice, &places, (words, count, on));
    }
    body.label(
        back,
        LABEL_FONT,
        LEFT,
        Look::at(places.sort_title).colour(LABEL).text(SORT_TITLE),
    );
    for (sort, coord) in Sort::ALL.into_iter().zip(places.sorts) {
        let current = sort == choices.sort;
        let choice = choice(body, back, height, coord, Target::SortBy(sort), current);
        body.label(
            choice,
            NAME_FONT,
            LEFT,
            Look::at(places.sort_words)
                .colour(if current { YELLOW } else { WHITE })
                .text(sort.label()),
        );
    }
}

/// A choice's button inside its frame, both highlighted while `on`.
fn choice(
    body: &mut Body,
    back: Parent,
    height: i32,
    coord: [i32; 4],
    target: Target,
    on: bool,
) -> Parent {
    let fill = if on { PICKED_ROW } else { ROW };
    let choice =
        Parent::Widget(body.button(back, PLAIN_SKIN, None, target, Look::at(coord).colour(fill)));
    let [_, _, width, tall] = coord;
    body.frame(
        choice,
        [0, 0, width, tall],
        border(height),
        &Look::at([0; 4]).colour(if on { YELLOW } else { OUTLINE }),
    );
    choice
}

/// A section choice's content: a tick while the section is shown, its name and its row count.
fn show_choice(
    body: &mut Body,
    choice: Parent,
    places: &MenuPlaces,
    (words, count, on): (&str, usize, bool),
) {
    body.image(choice, Look::at(places.tick).texture(TICK_ICON).shown(on));
    body.label(
        choice,
        NAME_FONT,
        LEFT,
        Look::at(places.show_words)
            .colour(if on { YELLOW } else { WHITE })
            .text(words),
    );
    body.label(
        choice,
        LABEL_FONT,
        RIGHT,
        Look::at(places.count).colour(LABEL).text(count.to_string()),
    );
}
