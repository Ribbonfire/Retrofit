//! Layout of Detailed's strips: the readings of the last 20 s below the box's text, on the game's large HUD backing.
//!
//! The left strip shows each window's longest frame as a bar, up to the 50 ms of a hitch, with lines at 60 and 30
//! frames a second. The right strip shows each window's tick rate as a dot, up to 48, with a line at the game's 40.
//! The newest window is at the right edge of each. Sizes are in 1080p pixels, scaled by the height of one of the box's
//! lines, so the strips match the text at whatever size the game draws its HUD, however many lines the box holds.
//!
//! The layout runs after the box's text is written, outside the readout's `catch_unwind`, so nothing here may panic
//! whatever size MyGUI reports.

use std::array;
use std::collections::VecDeque;

use super::meter::{Reading, SPAN_WINDOWS};
use super::status::{HITCH_MS, Status, whole};
use super::widget::TEXT_AT;

/// A widget's place under its parent, in pixels: left, top, width, height.
pub type Coord = [i32; 4];

/// The height of one of the box's lines at 1080p. The game's alert line (size 12) measures about 24 px there, and the
/// box's font is size 11; at 1080p the strips clear the text. A wrong pitch only scales the strips, it never moves
/// them onto the text.
const LINE_PITCH: f64 = 26.0;
const BAR_WIDTH: f64 = 3.0;
const BAR_GAP: f64 = 1.0;
const STRIP_HEIGHT: f64 = 40.0;
/// The gap between the text and the strips; `STRIP_GAP` is the gap between the two strips.
const TEXT_GAP: f64 = 8.0;
const STRIP_GAP: f64 = 24.0;
const DOT: f64 = 3.0;
const HAIRLINE: f64 = 1.0;
/// The backing's margins around the text and strips: left, top, right, bottom.
const MARGINS: [f64; 4] = [10.0, 6.0, 10.0, 8.0];
const FRAME_LINES_MS: [f64; 2] = [1000.0 / 60.0, 1000.0 / 30.0];
/// The tick strip tops out a fifth above the game's rate, so a steady 40 sits below the top.
const TOP_TICKS: f64 = 48.0;
const TICK_LINE: f64 = 40.0;
const HAIRLINE_COLOUR: [f32; 4] = [1.0, 1.0, 1.0, 0.45];
/// Larger than any text the box holds; bigger reported sizes are clamped to this.
const MOST_TEXT: i32 = 8192;

/// A widget's place and colour (RGBA).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub coord: Coord,
    pub colour: [f32; 4],
}

#[derive(Debug, PartialEq)]
pub struct Layout {
    /// The backing's place under the root; everything else is under the backing.
    pub backing: Coord,
    /// The frame strip's two lines, then the tick strip's line.
    pub hairlines: [Look; 3],
    /// One bar and one dot per window, oldest on the left; a window not yet counted has zero height.
    pub bars: [Look; SPAN_WINDOWS],
    pub dots: [Look; SPAN_WINDOWS],
}

/// Lays out the strips for the `recent` readings, oldest first, below text of the given (width, height) in
/// `line_count` lines (zero counts as one). `None` while the text has no height.
pub fn layout(text: [i32; 2], line_count: usize, recent: &VecDeque<Reading>) -> Option<Layout> {
    let [text_width, text_height] = text.map(|size| size.clamp(0, MOST_TEXT));
    if text_height == 0 {
        return None;
    }
    let scale = f64::from(text_height) / (line_count.max(1) as f64 * LINE_PITCH);
    let px = |size: f64| ((size * scale).round() as i32).max(1);
    let [left, top, right, bottom] = MARGINS.map(px);
    // The text's corner is fixed while the margins grow with the scale; past the corner they shrink, keeping the
    // backing inside the view.
    let (left, top) = (left.min(TEXT_AT[0]), top.min(TEXT_AT[1]));
    let (bar, gap, height, dot) = (px(BAR_WIDTH), px(BAR_GAP), px(STRIP_HEIGHT), px(DOT));
    let strip_width = SPAN_WINDOWS as i32 * (bar + gap) - gap;
    let frames_left = left;
    let ticks_left = frames_left + strip_width + px(STRIP_GAP);
    let strips_top = top + text_height + px(TEXT_GAP);
    let strips_bottom = strips_top + height;
    let content_width = text_width.max(ticks_left + strip_width - left);
    let backing = [
        TEXT_AT[0] - left,
        TEXT_AT[1] - top,
        left + content_width + right,
        strips_bottom + bottom,
    ];
    // How far up its strip `value` reaches, for a strip that tops out at `top_value`.
    let rise = |value: f64, top_value: f64| {
        (value.clamp(0.0, top_value) / top_value * f64::from(height)).round() as i32
    };
    let hairline = |strip_left: i32, value: f64, top_value: f64| Look {
        coord: [
            strip_left,
            strips_bottom - rise(value, top_value),
            strip_width,
            px(HAIRLINE),
        ],
        colour: HAIRLINE_COLOUR,
    };
    let hairlines = [
        hairline(frames_left, FRAME_LINES_MS[0], HITCH_MS),
        hairline(frames_left, FRAME_LINES_MS[1], HITCH_MS),
        hairline(ticks_left, TICK_LINE, TOP_TICKS),
    ];
    // The reading shown in the `slot`th place from the left; the newest is at the right edge.
    let reading = |slot: usize| {
        (slot + recent.len())
            .checked_sub(SPAN_WINDOWS)
            .and_then(|at| recent.get(at))
    };
    let x = |strip_left: i32, slot: usize| strip_left + slot as i32 * (bar + gap);
    let empty = |left: i32, width: i32| Look {
        coord: [left, strips_bottom, width, 0],
        colour: Status::Fine.colour(),
    };
    let bars = array::from_fn(|slot| match reading(slot) {
        Some(reading) => {
            let rise = rise(reading.longest_ms, HITCH_MS).max(1);
            Look {
                coord: [x(frames_left, slot), strips_bottom - rise, bar, rise],
                colour: Status::of_frame(reading.longest_ms).colour(),
            }
        }
        None => empty(x(frames_left, slot), bar),
    });
    let dots = array::from_fn(|slot| match reading(slot) {
        Some(reading) => {
            let centre = strips_bottom - rise(reading.ticks_per_second, TOP_TICKS);
            let dot_top = (centre - dot / 2).max(strips_top).min(strips_bottom - dot);
            Look {
                coord: [x(ticks_left, slot), dot_top, dot, dot],
                colour: Status::of_ticks(whole(reading.ticks_per_second)).colour(),
            }
        }
        None => empty(x(ticks_left, slot), dot),
    });
    Some(Layout {
        backing,
        hairlines,
        bars,
        dots,
    })
}

#[cfg(test)]
mod tests;
