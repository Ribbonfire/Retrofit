//! Layout of the panel's list: a scrolling window between the search and the footer, holding the RETROFIT and
//! WORKSHOP sections one above the other. Positions are in content coordinates, from the content's top left before
//! scrolling; only the list itself is positioned in the panel. Values are design pixels at 1080, scaled with the view
//! height.

use super::body::scaled;

/// The list in the panel, and the scroll bar track within the list.
const LIST: [i32; 4] = [36, 196, 562, 784];
const TRACK: [i32; 4] = [548, 10, 14, 764];
/// Minimum thumb length.
const LEAST_THUMB: i32 = 40;
/// A section's elements from its top: the title, the note beside it, the divider below, then the rows.
const TITLE: [i32; 4] = [0, 0, 140, 34];
const NOTE: [i32; 4] = [142, 0, 394, 34];
const DIVIDER: [i32; 4] = [0, 40, 536, 2];
const FIRST_ROW: i32 = 52;
const ROW: [i32; 2] = [536, 80];
const ROW_STEP: i32 = 90;
/// Space above the first section, between sections, and below the last row.
const TOP: i32 = 10;
const SECTION_GAP: i32 = 22;
const BOTTOM: i32 = 20;
/// The WORKSHOP section's message while it has no rows, and its RETRY button, from the section's top.
const MESSAGE: [i32; 4] = [0, 56, 536, 60];
const RETRY: [i32; 4] = [0, 124, 150, 40];

/// The message's line count and characters per line, in its font.
pub const MESSAGE_LINES: usize = 2;
pub const MESSAGE_CHARS: usize = 66;

/// The number of WORKSHOP row widgets: as many rows as the list can show at once, counting partial rows at the top and
/// bottom. They are refilled with the visible rows as the list scrolls.
pub const WORKSHOP_SLOTS: usize = 11;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListPlaces {
    /// The list's place in the panel.
    pub list: [i32; 4],
    pub track: [i32; 4],
    least_thumb: i32,
    pub title: [i32; 4],
    pub note: [i32; 4],
    pub divider: [i32; 4],
    first_row: i32,
    /// A row's width and height, and the distance between consecutive rows' tops.
    pub row: [i32; 2],
    pub row_step: i32,
    top: i32,
    section_gap: i32,
    bottom: i32,
    pub message: [i32; 4],
    pub retry: [i32; 4],
}

/// The two sections' positions in the list content, and the content height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sections {
    /// Each section's top, or `None` while it is hidden.
    pub retrofit: Option<i32>,
    pub workshop: Option<i32>,
    pub content: i32,
}

/// The WORKSHOP section's contents: rows, or a message (with RETRY below it when `retry`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filling {
    Rows(usize),
    Message { retry: bool },
}

impl ListPlaces {
    pub fn at(height: i32) -> Self {
        let at = |place| scaled(place, height);
        let one = |value| scaled([value, 0, 0, 0], height)[0];
        // Scale the bottom edge directly; rounding top and height separately could overlap the footer by a pixel.
        let [left, top, width, _] = at(LIST);
        let foot = one(LIST[1] + LIST[3]);
        Self {
            list: [left, top, width, foot - top],
            track: at(TRACK),
            least_thumb: one(LEAST_THUMB).max(1),
            title: at(TITLE),
            note: at(NOTE),
            divider: at(DIVIDER),
            first_row: one(FIRST_ROW),
            row: [one(ROW[0]), one(ROW[1])],
            row_step: one(ROW_STEP).max(1),
            top: one(TOP),
            section_gap: one(SECTION_GAP),
            bottom: one(BOTTOM),
            message: at(MESSAGE),
            retry: at(RETRY),
        }
    }

    /// The list's visible height.
    pub fn window(&self) -> i32 {
        self.list[3]
    }

    /// Section positions, with RETROFIT holding `retrofit` rows and WORKSHOP holding `workshop`; `None` hides a
    /// section.
    pub fn sections(&self, retrofit: Option<usize>, workshop: Option<Filling>) -> Sections {
        let mut top = self.top;
        let retrofit = retrofit.map(|parts| {
            let at = top;
            top = self.rows_end(at, parts) + self.section_gap;
            at
        });
        let workshop_top = workshop.map(|filling| {
            let at = top;
            top = match filling {
                Filling::Rows(rows) => self.rows_end(at, rows),
                Filling::Message { retry: false } => at + self.message[1] + self.message[3],
                Filling::Message { retry: true } => at + self.retry[1] + self.retry[3],
            } + self.section_gap;
            at
        });
        Sections {
            retrofit,
            workshop: workshop_top,
            content: top - self.section_gap + self.bottom,
        }
    }

    /// Row `index` of the section whose top is `section`, in content coordinates.
    pub fn row(&self, section: i32, index: usize) -> [i32; 4] {
        let top = section + self.first_row + self.row_step * index as i32;
        [0, top, self.row[0], self.row[1]]
    }

    /// Places a section element (title, note, divider, message, RETRY) in the section whose top is `section`.
    pub fn in_section(section: i32, [left, top, width, height]: [i32; 4]) -> [i32; 4] {
        [left, section + top, width, height]
    }

    /// The WORKSHOP rows visible at scroll `offset`, in a section at `section` holding `rows`: the first index and a
    /// count of at most `WORKSHOP_SLOTS`.
    pub fn rows_in_sight(&self, section: i32, rows: usize, offset: i32) -> (usize, usize) {
        let first_top = section + self.first_row;
        // A row is visible while its bottom edge is below the scroll offset.
        let above = offset - first_top - self.row[1];
        let first = if above < 0 {
            0
        } else {
            usize::try_from(above / self.row_step + 1).unwrap_or(usize::MAX)
        }
        .min(rows);
        let mut count = 0;
        while first + count < rows && count < WORKSHOP_SLOTS {
            let [_, top, _, _] = self.row(section, first + count);
            if top - offset >= self.window() {
                break;
            }
            count += 1;
        }
        (first, count)
    }

    /// The scroll bar thumb at scroll `offset` for `content` pixels of content; `None` when everything fits.
    pub fn thumb(&self, content: i32, offset: i32) -> Option<[i32; 4]> {
        let window = self.window();
        let overflow = content - window;
        if overflow <= 0 {
            return None;
        }
        let [left, top, width, track] = self.track;
        let thumb = (i64::from(track) * i64::from(window) / i64::from(content.max(1))) as i32;
        let thumb = thumb.clamp(self.least_thumb.min(track), track);
        let travel = track - thumb;
        let at =
            (i64::from(travel) * i64::from(offset.clamp(0, overflow)) / i64::from(overflow)) as i32;
        Some([left, top + at, width, thumb])
    }

    /// The scroll offset a drag starts from when the mouse goes down at `at` on the scroll bar: `offset` if `at` is on
    /// the thumb, otherwise the offset that centres the thumb on `at`.
    pub fn grabbed(&self, offset: i32, at: i32, content: i32) -> i32 {
        match self.thumb(content, offset) {
            Some([_, top, _, height]) if !(top..top + height).contains(&at) => {
                self.dragged(offset, at - (top + height / 2), content)
            }
            _ => offset,
        }
    }

    /// The scroll offset after dragging the thumb `by` pixels down from its position at `offset`.
    pub fn dragged(&self, offset: i32, by: i32, content: i32) -> i32 {
        let travel = self
            .thumb(content, offset)
            .map_or(0, |[_, _, _, thumb]| self.track[3] - thumb);
        if travel <= 0 {
            return self.clamped(offset, content);
        }
        let overflow = i64::from(content - self.window());
        let moved = i64::from(by) * overflow / i64::from(travel);
        (i64::from(offset) + moved).clamp(0, overflow) as i32
    }

    /// The scroll offset after a wheel turn of `turn` from `offset` (MyGUI uses 120 per notch, positive is up). One
    /// notch scrolls one row step; the result stays within `content`.
    pub fn scrolled(&self, offset: i32, turn: i32, content: i32) -> i32 {
        let moved = i64::from(turn) * i64::from(self.row_step) / 120;
        let offset = i64::from(offset) - moved;
        self.clamped(
            offset.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            content,
        )
    }

    /// Clamps `offset` to the scroll range of `content`.
    pub fn clamped(&self, offset: i32, content: i32) -> i32 {
        offset.clamp(0, (content - self.window()).max(0))
    }

    /// The scroll offset that brings `place` fully into view, or `offset` if it already is.
    pub fn reveal(&self, offset: i32, [_, top, _, height]: [i32; 4], content: i32) -> i32 {
        let window = self.window();
        let offset = if top < offset {
            top
        } else if top + height > offset + window {
            top + height - window
        } else {
            offset
        };
        self.clamped(offset, content)
    }

    fn rows_end(&self, section: i32, rows: usize) -> i32 {
        match rows {
            0 => section + self.divider[1] + self.divider[3],
            rows => self.row(section, rows - 1)[1] + self.row[1],
        }
    }
}

#[cfg(test)]
mod tests;
