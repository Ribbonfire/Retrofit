//! Layout of a Workshop item's row and card, in design pixels at 1080 scaled with the view height. Row elements are
//! relative to the row, card elements to the card. The card occupies the part card's place (`body::CardPlaces`), but
//! its art has a preview's 16:9 shape and is shorter, so everything below moves up and the description gets the space.

use super::body::{CARD_SUBTITLE, CARD_TITLE, ITEM_ART_SIZE, scaled};

/// A row's name and author, its right-hand text (right-aligned to the tag edge) and its SKIN tag to the left of that
/// text, plus the Workshop icon shown in the thumb until the item's picture is ready.
const NAME: [i32; 4] = [166, 10, 250, 32];
const BY: [i32; 4] = [166, 40, 250, 28];
const RIGHT: [i32; 4] = [296, 28, 220, 24];
const RIGHT_CHAR: f64 = 7.8;
const TAG_GAP: i32 = 13;
const TAG: [i32; 2] = [48, 22];
const TAG_TOP: i32 = 29;
const THUMB_ICON: [i32; 4] = [50, 20, 40, 40];
const ART_ICON: [i32; 4] = [180, 88, 60, 60];
/// How far the card's text moves up compared with a part card, whose art is 340 high.
const RAISED: i32 = 340 - ITEM_ART_SIZE[1];
/// The card's tags: SKIN for a community skin item, then WORKSHOP beside it.
const SKIN_TAG: [i32; 4] = [32, 429 - RAISED, 48, 22];
const WORKSHOP_TAG_WIDTH: i32 = 74;
const CARD_TAG_GAP: i32 = 8;
/// The card's statistics, description and buttons.
const FIRST_STAT: [i32; 4] = [32, 472 - RAISED, 356, 30];
const STAT_STEP: i32 = 34;
const DESCRIPTION: [i32; 4] = [32, 666 - RAISED, 356, 273];
const LIKE: [i32; 4] = [32, 876, 172, 40];
const DISLIKE: [i32; 4] = [215, 876, 173, 40];
const UNSUBSCRIBE: [i32; 4] = [32, 928, 356, 40];
const OPEN: [i32; 4] = [32, 980, 356, 52];

/// An item card's statistics: subscribed, updated, size, subscribers and rating.
pub const STATS: usize = 5;
/// Description line count and characters per line, and title length, in the card's fonts.
pub const DESCRIPTION_LINES: usize = 13;
pub const DESCRIPTION_CHARS: usize = 46;
pub const TITLE_CHARS: usize = 30;
/// A row title's length, and a skin row's, where the SKIN tag takes space from the title.
pub const ROW_TITLE_CHARS: usize = 26;
pub const SKIN_ROW_TITLE_CHARS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemRowPlaces {
    pub name: [i32; 4],
    pub by: [i32; 4],
    pub right: [i32; 4],
    pub thumb_icon: [i32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemCardPlaces {
    pub art: [i32; 4],
    pub art_icon: [i32; 4],
    pub title: [i32; 4],
    pub subtitle: [i32; 4],
    pub skin_tag: [i32; 4],
    pub stats: [[i32; 4]; STATS],
    pub description: [i32; 4],
    pub like: [i32; 4],
    pub dislike: [i32; 4],
    pub unsubscribe: [i32; 4],
    pub open: [i32; 4],
}

pub fn row_places(height: i32) -> ItemRowPlaces {
    let at = |place| scaled(place, height);
    ItemRowPlaces {
        name: at(NAME),
        by: at(BY),
        right: at(RIGHT),
        thumb_icon: at(THUMB_ICON),
    }
}

/// The card layout for a card `card_width` pixels wide in a view `height` pixels high.
pub fn card_places(card_width: i32, height: i32) -> ItemCardPlaces {
    let at = |place| scaled(place, height);
    let raised = |[left, top, width, tall]: [i32; 4]| at([left, top - RAISED, width, tall]);
    ItemCardPlaces {
        art: [0, 0, card_width, at([0, ITEM_ART_SIZE[1], 0, 0])[1]],
        art_icon: at(ART_ICON),
        title: raised(CARD_TITLE),
        subtitle: raised(CARD_SUBTITLE),
        skin_tag: at(SKIN_TAG),
        stats: std::array::from_fn(|index| {
            let [left, top, width, stat] = FIRST_STAT;
            at([left, top + STAT_STEP * index as i32, width, stat])
        }),
        description: at(DESCRIPTION),
        like: at(LIKE),
        dislike: at(DISLIKE),
        unsubscribe: at(UNSUBSCRIBE),
        open: at(OPEN),
    }
}

/// The card's WORKSHOP tag: next to SKIN for a `skin` item, otherwise in SKIN's place.
pub fn workshop_tag(skin: bool, height: i32) -> [i32; 4] {
    let [left, top, width, tag] = SKIN_TAG;
    let left = if skin {
        left + width + CARD_TAG_GAP
    } else {
        left
    };
    scaled([left, top, WORKSHOP_TAG_WIDTH, tag], height)
}

/// A row's SKIN tag, to the left of right-hand text `chars` characters long.
pub fn skin_tag(chars: usize, height: i32) -> [i32; 4] {
    let words = (RIGHT_CHAR * chars as f64).round() as i32;
    let [right_left, _, right_width, _] = RIGHT;
    let [width, tag] = TAG;
    let left = right_left + right_width - words - TAG_GAP - width;
    scaled([left, TAG_TOP, width, tag], height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_1080p_a_row_and_a_card_under_a_lower_art_match_the_design() {
        let row = row_places(1080);
        assert_eq!(row.name, NAME);
        assert_eq!(
            skin_tag(10, 1080),
            [377, 29, 48, 22],
            "SKIN beside \"2 days ago\""
        );
        let card = card_places(420, 1080);
        assert_eq!(card.art, [0, 0, 420, 236]);
        assert_eq!(card.title, [32, 254, 356, 38]);
        assert_eq!(card.stats[4], [32, 504, 356, 30]);
        assert_eq!(workshop_tag(true, 1080), [88, 325, 74, 22], "beside SKIN");
        assert_eq!(workshop_tag(false, 1080), [32, 325, 74, 22]);
        assert_eq!(card.open, OPEN);
    }

    #[test]
    fn the_cards_text_clears_its_buttons_and_its_buttons_one_another() {
        for height in [720, 768, 1080, 1440, 2160] {
            let card = card_places(height, height);
            assert!(card.art[3] <= card.title[1], "{height}");
            let [_, last_top, _, last] = card.stats[STATS - 1];
            assert!(last_top + last <= card.description[1], "{height}");
            let [_, top, _, text] = card.description;
            assert!(top + text <= card.like[1], "{height}");
            assert!(card.like[0] + card.like[2] < card.dislike[0], "{height}");
            assert!(
                card.like[1] + card.like[3] <= card.unsubscribe[1],
                "{height}"
            );
            assert!(
                card.unsubscribe[1] + card.unsubscribe[3] <= card.open[1],
                "{height}"
            );
        }
    }

    #[test]
    fn the_skin_tag_leaves_the_name_room_beside_the_longest_right_side() {
        let [name_left, ..] = NAME;
        for chars in ["just now", "12 months ago", "48.9K", "96%"].map(str::len) {
            let [left, ..] = skin_tag(chars, 1080);
            assert!(left >= name_left + 150, "{chars}");
        }
    }
}
