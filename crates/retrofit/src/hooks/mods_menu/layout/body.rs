//! Layout of the panel body below the header: the search with the show/sort and WORKSHOP buttons beside it, the list
//! (`list`), the footer with DEFAULT, and the card for the selected entry.
//!
//! Every position is given in design pixels for a 1080-high view, relative to the panel, and scaled with the view
//! height like the header. A row's elements are positioned relative to the row, so the row moves as a unit when the
//! list scrolls or the search filters out rows above it.

use super::super::catalogue::Picture;
use super::list::ListPlaces;
use crate::features::Part;

/// The view height the design pixels refer to.
const DESIGN_HEIGHT: f64 = 1080.0;

const SEARCH: [i32; 4] = [36, 122, 344, 44];
const SEARCH_ICON: [i32; 4] = [48, 135, 18, 18];
const SEARCH_TEXT: [i32; 4] = [78, 122, 282, 44];
/// The show/sort button with its three slider lines and knobs, and WORKSHOP with the Workshop icon.
const SORT: [i32; 4] = [392, 122, 44, 44];
const SORT_LINE: [i32; 4] = [12, 14, 20, 2];
const SORT_LINE_STEP: i32 = 7;
const SORT_KNOB: [i32; 2] = [6, 6];
const SORT_KNOBS: [i32; 3] = [16, 24, 12];
/// The dot on the show/sort button while a section is hidden or the order is not the default.
const SORT_DOT: [i32; 4] = [33, 5, 6, 6];
const WORKSHOP: [i32; 4] = [452, 122, 142, 44];
const WORKSHOP_ICON: [i32; 4] = [14, 11, 22, 22];
const WORKSHOP_WORDS: [i32; 4] = [44, 0, 92, 44];
/// The footer band below the list, its alert icon and its note.
const FOOT: [i32; 4] = [0, 980, 630, 100];
const NOTE_ICON: [i32; 4] = [40, 1015, 30, 30];
const FOOT_NOTE: [i32; 4] = [84, 1000, 344, 80];
/// The footer note's line count and characters per line, in its font.
pub const FOOT_NOTE_LINES: usize = 3;
pub const FOOT_NOTE_CHARS: usize = 44;
const DEFAULT: [i32; 4] = [444, 1018, 150, 44];

const ROW_THUMB: [i32; 4] = [0, 0, 140, 80];
const ROW_NAME: [i32; 4] = [166, 10, 300, 32];
const ROW_LINE: [i32; 4] = [166, 40, 300, 28];
/// A row's tag: its right edge, top and height within the row, and its width as padding plus a fixed advance per
/// character (12 px Shentox SemiBold with 1 px letter spacing).
const ROW_TAG_RIGHT: i32 = 516;
const ROW_TAG_TOP: i32 = 28;
/// A tag too long to fit beside the row's summary line moves up beside the name, centred on it.
const ROW_TAG_RAISED_TOP: i32 = 14;
const ROW_TAG_HEIGHT: i32 = 24;
const TAG_ROOM: i32 = 20;
const TAG_CHAR: f64 = 8.5;
/// Frame line width, for a selected row, a tag and the search.
const BORDER: i32 = 2;
/// An include's tick size, and the indent of its text from the tick's left edge.
const TICK: i32 = 20;
const INCLUDE_INDENT: i32 = 28;
/// The padding a row's picture and the card's leave around the game's image, both sides combined.
const THUMB_PAD: [i32; 2] = [20, 10];
const ART_PAD: [i32; 2] = [90, 70];
/// The blueprint grid behind a picture: one line every `GRID_PITCH` pixels from the frame's top left, over a thumb and
/// over the card art at design size.
const GRID_PITCH: i32 = 14;
const THUMB_SIZE: [i32; 2] = [140, 80];
const ART_SIZE: [i32; 2] = [420, 340];
/// An item card's art: a 16:9 preview across the card, the shape the game's own tools produce.
pub(super) const ITEM_ART_SIZE: [i32; 2] = [420, 236];
/// The number of grid lines in a thumb and in the art, both directions together.
pub const THUMB_GRID_LINES: usize = grid_count(THUMB_SIZE);
pub const ART_GRID_LINES: usize = grid_count(ART_SIZE);
pub const ITEM_ART_GRID_LINES: usize = grid_count(ITEM_ART_SIZE);

/// The card's left edge; it extends to the panel's right edge and the bottom of the view.
const CARD_LEFT: i32 = 630;
/// The height of the picture across the card's top.
const CARD_ART_HEIGHT: i32 = 340;
pub(super) const CARD_TITLE: [i32; 4] = [32, 358, 356, 38];
pub(super) const CARD_SUBTITLE: [i32; 4] = [32, 396, 356, 26];
const CARD_TAG: [i32; 4] = [32, 429, 70, 22];
/// The Outfit card's COMMUNITY SKINS tag, right-aligned on its statistic's line.
const SKINS_TAG: [i32; 2] = [74, 22];
const FIRST_STAT: [i32; 4] = [32, 472, 356, 30];
const STAT_STEP: i32 = 34;
/// The gap between the last statistic and the description, and the description's line height.
const DESCRIPTION_GAP: i32 = 24;
const LINE_HEIGHT: i32 = 21;
/// The includes list: its heading below the description, then one line per include.
const INCLUDES_GAP: i32 = 30;
const INCLUDE_STEP: i32 = 30;
const ON: [i32; 4] = [32, 980, 172, 48];
const OFF: [i32; 4] = [215, 980, 173, 48];

/// The RETROFIT section's rows, one per part.
pub const ROWS: usize = Part::ALL.len();
/// The most statistics a part card has, and its room for description lines and includes.
pub const MOST_STATS: usize = 4;
pub const DESCRIPTION_LINES: usize = 3;
pub const INCLUDES: usize = 4;

/// The body layout, relative to the panel; row elements are relative to the row, card elements to the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BodyPlaces {
    pub search: [i32; 4],
    pub search_icon: [i32; 4],
    pub search_text: [i32; 4],
    pub sort: [i32; 4],
    /// The show/sort button's slider lines and knobs, relative to the button.
    pub sort_lines: [[i32; 4]; 3],
    pub sort_knobs: [[i32; 4]; 3],
    pub sort_dot: [i32; 4],
    pub workshop: [i32; 4],
    /// The Workshop icon and the caption, relative to the WORKSHOP button.
    pub workshop_icon: [i32; 4],
    pub workshop_words: [i32; 4],
    pub list: ListPlaces,
    pub row: RowPlaces,
    pub foot: [i32; 4],
    pub note_icon: [i32; 4],
    pub foot_note: [i32; 4],
    pub default: [i32; 4],
    pub card: CardPlaces,
}

/// A row's elements, relative to the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowPlaces {
    pub thumb: [i32; 4],
    /// The padding around the picture in the thumb, both sides combined.
    pub thumb_pad: [i32; 2],
    pub name: [i32; 4],
    pub line: [i32; 4],
}

/// The card, relative to the panel, and its elements, relative to the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardPlaces {
    pub card: [i32; 4],
    pub art: [i32; 4],
    /// The padding around the picture in the art, both sides combined.
    pub art_pad: [i32; 2],
    pub title: [i32; 4],
    pub subtitle: [i32; 4],
    pub tag: [i32; 4],
    /// Each statistic's line, top to bottom.
    pub stats: [[i32; 4]; MOST_STATS],
    /// The COMMUNITY SKINS tag, on the last statistic's line.
    pub skins_tag: [i32; 4],
    pub on: [i32; 4],
    pub off: [i32; 4],
}

/// A card's text below its statistics. Its position depends on how many statistics the card has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextPlaces {
    pub description: [i32; 4],
    pub includes_title: [i32; 4],
    /// Each include's tick and its text.
    pub ticks: [[i32; 4]; INCLUDES],
    pub includes: [[i32; 4]; INCLUDES],
}

/// The body layout for a panel `panel_width` pixels wide in a view `height` pixels high.
pub fn body_places(panel_width: i32, height: i32) -> BodyPlaces {
    let card_left = scaled([CARD_LEFT, 0, 0, 0], height)[0];
    let card_width = (panel_width - card_left).max(0);
    let at = |place| scaled(place, height);
    let stat = |index: usize| {
        let [left, top, width, stat_height] = FIRST_STAT;
        at([left, top + STAT_STEP * index as i32, width, stat_height])
    };
    BodyPlaces {
        search: at(SEARCH),
        search_icon: at(SEARCH_ICON),
        search_text: at(SEARCH_TEXT),
        sort: at(SORT),
        sort_lines: std::array::from_fn(|index| {
            let [left, top, width, line] = SORT_LINE;
            at([left, top + SORT_LINE_STEP * index as i32, width, line])
        }),
        sort_knobs: std::array::from_fn(|index| {
            let [_, top, _, line] = SORT_LINE;
            let [width, knob] = SORT_KNOB;
            let middle = top + SORT_LINE_STEP * index as i32 + line / 2;
            at([
                SORT_KNOBS[index] - width / 2,
                middle - knob / 2,
                width,
                knob,
            ])
        }),
        sort_dot: at(SORT_DOT),
        workshop: at(WORKSHOP),
        workshop_icon: at(WORKSHOP_ICON),
        workshop_words: at(WORKSHOP_WORDS),
        list: ListPlaces::at(height),
        row: RowPlaces {
            thumb: at(ROW_THUMB),
            name: at(ROW_NAME),
            line: at(ROW_LINE),
            thumb_pad: pad(THUMB_PAD, height),
        },
        foot: at(FOOT),
        note_icon: at(NOTE_ICON),
        foot_note: at(FOOT_NOTE),
        default: at(DEFAULT),
        card: CardPlaces {
            card: [card_left, 0, card_width, height],
            art: [0, 0, card_width, at([0, CARD_ART_HEIGHT, 0, 0])[1]],
            art_pad: pad(ART_PAD, height),
            title: at(CARD_TITLE),
            subtitle: at(CARD_SUBTITLE),
            tag: at(CARD_TAG),
            stats: std::array::from_fn(stat),
            skins_tag: {
                let [left, top, width, line] = FIRST_STAT;
                let [tag_width, tag] = SKINS_TAG;
                at([
                    left + width - tag_width,
                    top + STAT_STEP * (MOST_STATS as i32 - 1) + (line - tag) / 2,
                    tag_width,
                    tag,
                ])
            },
            on: at(ON),
            off: at(OFF),
        },
    }
}

/// The card's description and includes in a view `height` pixels high, below `stats` statistics (capped at
/// `MOST_STATS`).
pub fn text_places(height: i32, stats: usize) -> TextPlaces {
    let stats = stats.min(MOST_STATS) as i32;
    let [left, first_stat, width, _] = FIRST_STAT;
    let description_top = first_stat + STAT_STEP * stats + DESCRIPTION_GAP;
    let description_height = LINE_HEIGHT * DESCRIPTION_LINES as i32;
    let includes_top = description_top + description_height + INCLUDES_GAP;
    let at = |place| scaled(place, height);
    TextPlaces {
        description: at([left, description_top, width, description_height]),
        includes_title: at([left, includes_top, width, INCLUDE_STEP]),
        ticks: std::array::from_fn(|index| {
            let top = includes_top + INCLUDE_STEP * (index as i32 + 1) + (INCLUDE_STEP - TICK) / 2;
            at([left, top, TICK, TICK])
        }),
        includes: std::array::from_fn(|index| {
            at([
                left + INCLUDE_INDENT,
                includes_top + INCLUDE_STEP * (index as i32 + 1),
                width - INCLUDE_INDENT,
                INCLUDE_STEP,
            ])
        }),
    }
}

/// A picture's placement in a frame: the clip, relative to the frame's parent, and the whole image inside the clip, so
/// the hidden part falls outside it. A picture on the grid keeps `pad` clear around it (both sides combined), with its
/// visible part fitted and centred. A filling picture uses the frame as its clip and aligns the bottom of its visible
/// part with the frame's bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PicturePlaces {
    pub clip: [i32; 4],
    pub image: [i32; 4],
}

pub fn picture_places(frame: [i32; 4], pad: [i32; 2], picture: &Picture) -> PicturePlaces {
    let [left, top, width, height] = frame;
    let room = [(width - pad[0]).max(1), (height - pad[1]).max(1)];
    let [image_width, image_height] = picture.size.map(|side| side.max(1));
    let shown = picture.shown_height.clamp(1, image_height);
    if picture.fills {
        let factor =
            (f64::from(width) / f64::from(image_width)).max(f64::from(height) / f64::from(shown));
        let side = |value: i32| (f64::from(value) * factor).ceil() as i32;
        let whole = [side(image_width), side(image_height)];
        let above = (f64::from(shown) * factor).floor() as i32 - height;
        return PicturePlaces {
            clip: frame,
            image: [(width - whole[0]) / 2, -above.max(0), whole[0], whole[1]],
        };
    }
    let factor =
        (f64::from(room[0]) / f64::from(image_width)).min(f64::from(room[1]) / f64::from(shown));
    let side = |value: i32| (f64::from(value) * factor).round() as i32;
    let clip = [side(image_width), side(shown)];
    PicturePlaces {
        clip: [
            left + (width - clip[0]) / 2,
            top + (height - clip[1]) / 2,
            clip[0],
            clip[1],
        ],
        image: [0, 0, clip[0], side(image_height)],
    }
}

/// A row's tag for `chars` characters, relative to the row, in a view `height` pixels high. The right edge is fixed.
/// The tag is vertically centred on the row while it clears the summary line, and moves up beside the name when it
/// would overlap the line (as OFF AFTER RESTART does).
pub fn row_tag(chars: usize, height: i32) -> [i32; 4] {
    let width = TAG_ROOM + (TAG_CHAR * chars as f64).round() as i32;
    let left = ROW_TAG_RIGHT - width;
    let top = if left >= ROW_LINE[0] + ROW_LINE[2] {
        ROW_TAG_TOP
    } else {
        ROW_TAG_RAISED_TOP
    };
    scaled([left, top, width, ROW_TAG_HEIGHT], height)
}

/// Frame line width in a view `height` pixels high, at least one pixel.
pub fn border(height: i32) -> i32 {
    scaled([BORDER, 0, 0, 0], height)[0].max(1)
}

fn pad(pad: [i32; 2], height: i32) -> [i32; 2] {
    let [x, y, _, _] = scaled([pad[0], pad[1], 0, 0], height);
    [x, y]
}

/// A thumb's grid lines, relative to the thumb, in a view `height` pixels high: vertical lines from the left, then
/// horizontal lines from the top, each at least one pixel thick.
pub fn thumb_grid(height: i32) -> [[i32; 4]; THUMB_GRID_LINES] {
    grid_lines(THUMB_SIZE, height)
}

/// The card art's grid lines, as for `thumb_grid`.
pub fn art_grid(height: i32) -> [[i32; 4]; ART_GRID_LINES] {
    grid_lines(ART_SIZE, height)
}

/// An item card art's grid lines, as for `thumb_grid`.
pub fn item_art_grid(height: i32) -> [[i32; 4]; ITEM_ART_GRID_LINES] {
    grid_lines(ITEM_ART_SIZE, height)
}

fn grid_lines<const N: usize>(size: [i32; 2], height: i32) -> [[i32; 4]; N] {
    let [width, tall] = size;
    let upright = (width as u32).div_ceil(GRID_PITCH as u32) as i32;
    std::array::from_fn(|index| {
        let index = index as i32;
        let line = if index < upright {
            scaled([GRID_PITCH * index, 0, 1, tall], height)
        } else {
            scaled([0, GRID_PITCH * (index - upright), width, 1], height)
        };
        let [left, top, line_width, line_height] = line;
        [left, top, line_width.max(1), line_height.max(1)]
    })
}

const fn grid_count(size: [i32; 2]) -> usize {
    let pitch = GRID_PITCH as u32;
    ((size[0] as u32).div_ceil(pitch) + (size[1] as u32).div_ceil(pitch)) as usize
}

/// Scales `place` from design pixels to a view `height` pixels high.
pub(super) fn scaled(place: [i32; 4], height: i32) -> [i32; 4] {
    let factor = f64::from(height) / DESIGN_HEIGHT;
    place.map(|value| (f64::from(value) * factor).round() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pictures;

    #[test]
    fn the_pictures_kept_are_sharp_on_a_4k_screen() {
        assert_eq!(pictures::THUMB, THUMB_SIZE.map(|side| 2 * side));
        assert_eq!(pictures::ART, ITEM_ART_SIZE.map(|side| 2 * side));
    }

    #[test]
    fn at_1080p_every_place_matches_the_design() {
        let places = body_places(1050, 1080);
        assert_eq!(places.search, SEARCH);
        assert_eq!(places.sort, SORT);
        assert_eq!(places.workshop, WORKSHOP);
        assert_eq!(places.sort_lines[2], [12, 28, 20, 2]);
        assert_eq!(places.sort_knobs[1], [21, 19, 6, 6], "on the middle line");
        assert_eq!(row_tag(2, 1080), [479, 28, 37, 24], "ON");
        assert_eq!(row_tag(3, 1080), [470, 28, 46, 24], "OFF");
        assert_eq!(row_tag(17, 1080), [351, 14, 165, 24], "OFF AFTER RESTART");
        assert_eq!(border(1080), 2);
        assert_eq!(border(200), 1, "never thinner than a pixel");
        assert_eq!(places.foot, [0, 980, 630, 100]);
        assert_eq!(places.card.card, [630, 0, 420, 1080]);
        assert_eq!(places.card.stats[3], [32, 574, 356, 30]);
        assert_eq!(
            places.card.skins_tag,
            [314, 578, 74, 22],
            "right in the last line"
        );
        assert_eq!(places.sort_dot, SORT_DOT);
        assert_eq!(places.default, DEFAULT);
    }

    #[test]
    fn a_picture_is_fitted_into_its_frames_room_centred_with_its_cut_part_below_the_clip() {
        let square = Picture {
            texture: "square.png",
            size: [114, 114],
            shown_height: 114,
            fills: false,
        };
        let thumb = picture_places([0, 0, 140, 80], THUMB_PAD, &square);
        assert_eq!(thumb.clip, [35, 5, 70, 70], "the height's room decides");
        assert_eq!(thumb.image, [0, 0, 70, 70]);
        let tall = Picture {
            texture: "tall.png",
            size: [300, 380],
            shown_height: 225,
            fills: false,
        };
        let art = picture_places([0, 0, 420, 340], ART_PAD, &tall);
        assert_eq!(art.clip, [45, 46, 330, 248], "the width's room decides");
        assert_eq!(
            art.image,
            [0, 0, 330, 418],
            "the whole image, its foot cut by the clip"
        );
        let wide = picture_places(
            [10, 20, 140, 80],
            [0, 0],
            &Picture {
                size: [280, 80],
                ..square
            },
        );
        assert_eq!(
            wide.clip,
            [10, 40, 140, 40],
            "the width's room decides, in the frame's parent"
        );
        let landscape = Picture {
            texture: "landscape.png",
            size: [310, 310],
            shown_height: 230,
            fills: true,
        };
        let filled = picture_places([0, 0, 140, 80], THUMB_PAD, &landscape);
        assert_eq!(filled.clip, [0, 0, 140, 80], "the whole frame, no pad");
        assert_eq!(
            filled.image,
            [0, -23, 140, 140],
            "the width fills, the top is cut, 230 of 310 down is the frame's foot"
        );
        let filled = picture_places([0, 0, 420, 340], ART_PAD, &landscape);
        assert_eq!(
            filled.image,
            [-19, 0, 459, 459],
            "the height fills, the sides are cut"
        );
        let squeezed = picture_places([0, 0, 10, 10], [20, 20], &tall);
        assert!(
            squeezed.clip[2] >= 0 && squeezed.clip[3] >= 0,
            "no room gives a dot, not a crash"
        );
    }

    #[test]
    fn the_grids_lines_stand_every_pitch_from_the_top_left_and_never_vanish() {
        assert_eq!(THUMB_GRID_LINES, 10 + 6);
        assert_eq!(ART_GRID_LINES, 30 + 25);
        let thumb = thumb_grid(1080);
        assert_eq!(thumb[0], [0, 0, 1, 80]);
        assert_eq!(thumb[9], [126, 0, 1, 80]);
        assert_eq!(thumb[10], [0, 0, 140, 1]);
        assert_eq!(thumb[15], [0, 70, 140, 1]);
        let small = thumb_grid(360);
        assert!(
            small.iter().all(|line| line[2] >= 1 && line[3] >= 1),
            "a third of a pixel is a pixel"
        );
        assert_eq!(art_grid(1080)[29], [406, 0, 1, 340]);
    }

    #[test]
    fn every_status_tag_clears_its_rows_line_and_a_raised_one_the_longest_name() {
        use crate::hooks::mods_menu::{catalogue::ENTRIES, view::tag_text};
        use crate::hooks::part_switches::Status;
        // The name font's advance per character at 1080 ("Maps and Editors" is 133 px wide), rounded up.
        const NAME_CHAR: i32 = 9;
        let longest_name = (ENTRIES.iter())
            .map(|entry| entry.name.len() as i32)
            .max()
            .expect("entries");
        let [line_left, line_top, line_width, _] = ROW_LINE;
        let statuses = [
            Status::On,
            Status::Off,
            Status::OffAfterRestart,
            Status::OnAfterRestart,
        ];
        for text in statuses.map(tag_text) {
            let [left, top, _, height] = row_tag(text.len(), 1080);
            let beside_line = left >= line_left + line_width;
            let above_line = top + height <= line_top;
            assert!(beside_line || above_line, "{text}");
            if !beside_line {
                assert!(left >= ROW_NAME[0] + longest_name * NAME_CHAR, "{text}");
            }
        }
    }

    #[test]
    fn at_768p_every_place_shrinks_with_the_view() {
        let places = body_places(746, 768);
        assert_eq!(places.search, [26, 87, 245, 31]);
        assert_eq!(places.workshop, [321, 87, 101, 31]);
        assert_eq!(places.card.card, [448, 0, 298, 768]);
        assert_eq!(places.card.on, [23, 697, 122, 34]);
    }

    #[test]
    fn the_rows_and_the_card_stay_inside_the_list_and_the_panel() {
        for height in [720, 768, 1080, 1440, 2160] {
            let panel = crate::hooks::mods_menu::layout::panel_places(height * 2, height)
                .expect("a plausible view")
                .panel;
            let places = body_places(panel[2], height);
            let list_width = scaled([CARD_LEFT, 0, 0, 0], height)[0];
            let [_, foot_top, _, _] = places.foot;
            let [left, top, width, list_height] = places.list.list;
            assert!(left >= 0 && left + width <= list_width, "{height}");
            assert!(top + list_height <= foot_top, "{height}");
            let [search_left, search_top, _, search_height] = places.search;
            assert!(
                top >= search_top + search_height,
                "{height}: the list under the search"
            );
            for button in [places.sort, places.workshop] {
                assert!(
                    button[0] > search_left && button[0] + button[2] <= list_width,
                    "{height}"
                );
            }
            let [_, _, row_width, _] = places.list.row(0, 0);
            assert!(
                row_width <= places.list.track[0],
                "{height}: the rows clear the scroll bar"
            );
            let [card_left, _, card_width, card_height] = places.card.card;
            assert_eq!(card_left + card_width, panel[2], "{height}");
            assert_eq!(card_height, height);
            for place in [places.card.on, places.card.off, places.card.art] {
                assert!(
                    place[0] >= 0 && place[0] + place[2] <= card_width,
                    "{height}: {place:?}"
                );
            }
        }
    }

    #[test]
    fn a_card_with_fewer_statistics_lifts_its_text_and_every_line_clears_the_switches() {
        let full = text_places(1080, MOST_STATS);
        let short = text_places(1080, 2);
        assert_eq!(full.description[1] - short.description[1], 2 * STAT_STEP);
        assert_eq!(full.description, [32, 632, 356, 63]);
        assert_eq!(
            text_places(1080, MOST_STATS + 5),
            full,
            "never past the most"
        );
        for height in [720, 1080, 2160] {
            let on_top = body_places(height, height).card.on[1];
            let text = text_places(height, MOST_STATS);
            let [_, last_top, _, last_height] = text.includes[INCLUDES - 1];
            assert!(last_top + last_height <= on_top, "{height}");
            for (tick, include) in text.ticks.iter().zip(&text.includes) {
                assert!(
                    tick[0] + tick[2] < include[0],
                    "{height}: the tick left of its text"
                );
                assert!(tick[1] >= include[1] && tick[1] + tick[3] <= include[1] + include[3]);
            }
        }
    }
}
