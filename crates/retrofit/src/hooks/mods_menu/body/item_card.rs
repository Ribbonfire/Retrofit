//! A Workshop item's card: picture, title, author, tags, statistics and description, then LIKE and DISLIKE (the
//! player's current vote is highlighted), UNSUBSCRIBE, which asks for a second click to confirm, and OPEN IN WORKSHOP.

use super::super::layout::body::{self, BodyPlaces};
use super::super::layout::item::{self, STATS};
use super::super::view::Target;
use super::super::workshop::ItemCard;
use super::{
    BUTTON_FONT, Body, CARD, DESCRIPTION, LABEL, LABEL_FONT, LEFT, LEFT_TOP, LINE_ON_CARD, Look,
    MUTED, PRIMARY_BUTTON_SKIN, Parent, RIGHT, SWITCH_FONT, TEXT_FONT, TITLE_FONT, Tag, WHITE,
    YELLOW, by_line, in_card,
};

const SKIN_TEXT: &str = "SKIN";
const WORKSHOP_TEXT: &str = "WORKSHOP";
const LIKE_TEXT: &str = "LIKE";
const DISLIKE_TEXT: &str = "DISLIKE";
const UNSUBSCRIBE_TEXT: &str = "UNSUBSCRIBE";
const CONFIRM_TEXT: &str = "CONFIRM UNSUBSCRIBE";
const OPEN_TEXT: &str = "OPEN IN WORKSHOP";
const STAT_LABELS: [&str; STATS] = ["SUBSCRIBED", "UPDATED", "SIZE", "SUBSCRIBERS", "RATING"];

pub(super) fn card(
    body: &mut Body,
    places: &BodyPlaces,
    height: i32,
    item: Option<&ItemCard>,
    picture: Option<&String>,
) {
    let shown = item.is_some();
    let card = places.card;
    let item_places = item::card_places(card.card[2], height);
    let back =
        Parent::Widget(body.fill(Parent::Panel, Look::at(card.card).colour(CARD).shown(shown)));
    body.item_picture(
        back,
        item_places.art,
        &body::item_art_grid(height),
        item_places.art_icon,
        (picture, 0),
    );
    let words = |text: fn(&ItemCard) -> &str| item.map_or("", text).to_owned();
    body.label(
        back,
        TITLE_FONT,
        LEFT,
        Look::at(item_places.title)
            .colour(WHITE)
            .text(words(|item| &item.card.title)),
    );
    let by = item.map_or_else(String::new, |item| by_line(&item.card.by));
    body.label(
        back,
        TEXT_FONT,
        LEFT,
        Look::at(item_places.subtitle).colour(MUTED).text(by),
    );
    let skin = item.is_some_and(|item| item.card.skin);
    body.tag(
        back,
        &Tag::new(item_places.skin_tag, height, SKIN_TEXT, true, CARD).shown(skin),
    );
    body.tag(
        back,
        &Tag::new(
            item::workshop_tag(skin, height),
            height,
            WORKSHOP_TEXT,
            false,
            CARD,
        ),
    );
    let values: [String; STATS] = item.map_or_else(Default::default, |item| {
        let card = &item.card;
        [
            card.subscribed.clone(),
            card.updated.clone(),
            card.size.clone(),
            card.subscribers.clone(),
            card.rating.clone(),
        ]
    });
    for (index, (label, value)) in STAT_LABELS.iter().zip(values).enumerate() {
        let coord = item_places.stats[index];
        let [left, top, width, stat] = coord;
        body.label(
            back,
            LABEL_FONT,
            LEFT,
            Look::at(coord).colour(LABEL).text(*label),
        );
        body.label(
            back,
            LABEL_FONT,
            RIGHT,
            Look::at(coord).colour(YELLOW).text(value),
        );
        body.fill(
            back,
            Look::at([left, top + stat - 1, width, 1])
                .colour(LINE_ON_CARD)
                .shown(index + 1 < STATS),
        );
    }
    let description = item.map_or_else(String::new, |item| item.card.description.join("\n"));
    body.label(
        back,
        TEXT_FONT,
        LEFT_TOP,
        Look::at(item_places.description)
            .colour(DESCRIPTION)
            .text(description),
    );
    let vote = item.and_then(|item| item.vote).flatten();
    for (target, coord, words, up) in [
        (Target::Like, item_places.like, LIKE_TEXT, true),
        (Target::Dislike, item_places.dislike, DISLIKE_TEXT, false),
    ] {
        body.pair(
            BUTTON_FONT,
            target,
            in_card(card.card, coord),
            [words, words],
            shown.then_some(vote == Some(up)),
        );
    }
    body.pair(
        BUTTON_FONT,
        Target::Unsubscribe,
        in_card(card.card, item_places.unsubscribe),
        [CONFIRM_TEXT, UNSUBSCRIBE_TEXT],
        item.map(|item| item.confirming),
    );
    body.button(
        Parent::Panel,
        PRIMARY_BUTTON_SKIN,
        Some(SWITCH_FONT),
        Target::OpenItem,
        Look::at(in_card(card.card, item_places.open))
            .text(OPEN_TEXT)
            .shown(shown),
    );
}
