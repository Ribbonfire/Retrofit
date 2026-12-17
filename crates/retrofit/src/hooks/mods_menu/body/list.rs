//! The list: a single clipping widget down the panel holding the RETROFIT and WORKSHOP sections one above the other,
//! scrolling together, with a scroll bar on the right whose track takes mouse input. The clip is a Button, so MyGUI
//! hit-tests the rows inside it and the clip receives wheel events in the gaps between them.
//!
//! RETROFIT has one row per part. WORKSHOP has a fixed pool of row widgets (`WORKSHOP_SLOTS`) that are refilled with
//! whichever rows are visible as the list scrolls.

use retrofit_ugc::card;
use retrofit_ugc::section::Row as ItemRow;

use super::super::catalogue;
use super::super::layout::body::{self, BodyPlaces, ROWS};
use super::super::layout::item::{self, ItemRowPlaces};
use super::super::layout::list::{
    Filling, ListPlaces, MESSAGE_CHARS, MESSAGE_LINES, Sections, WORKSHOP_SLOTS,
};
use super::super::view::{self, Row as PartRow, Target};
use super::super::workshop::WorkshopView;
use super::{
    BUTTON_FONT, Body, CLEAR_SKIN, IDLE_BUTTON_SKIN, LABEL, LABEL_FONT, LEFT, LINE_ON_BODY, Look,
    MUTED, NAME_FONT, PICKED_ROW, PLAIN_SKIN, Parent, RIGHT, ROW, SEARCH_FILL, Shown, TEXT_FONT,
    Tag, WHITE, YELLOW, by_line,
};
use crate::hooks::part_switches::Status;

const RETROFIT_TITLE: &str = "RETROFIT";
const WORKSHOP_TITLE: &str = "WORKSHOP";
const BUILT_IN: &str = "BUILT IN";
const RETRY_TEXT: &str = "RETRY";
const SKIN_TEXT: &str = "SKIN";

/// Section positions in the list content: RETROFIT with `parts` rows if `retrofit` is shown, and WORKSHOP if
/// `workshop` is `Some`.
pub fn sections(
    list: &ListPlaces,
    retrofit: bool,
    parts: usize,
    workshop: Option<&WorkshopView>,
) -> Sections {
    list.sections(retrofit.then_some(parts), workshop.map(filling))
}

/// The WORKSHOP rows visible at `scroll`, as the first index and a count; each occupies one slot.
pub fn rows_in_sight(
    list: &ListPlaces,
    sections: &Sections,
    workshop: Option<&WorkshopView>,
    scroll: i32,
) -> (usize, usize) {
    match (sections.workshop, workshop) {
        (Some(top), Some(workshop)) => list.rows_in_sight(top, workshop.rows.len(), scroll),
        _ => (0, 0),
    }
}

fn filling(workshop: &WorkshopView) -> Filling {
    match workshop.message {
        Some(_) => Filling::Message {
            retry: workshop.retry,
        },
        None => Filling::Rows(workshop.rows.len()),
    }
}

pub(super) fn list(body: &mut Body, places: &BodyPlaces, height: i32, shown: &Shown<'_>) {
    let list = &places.list;
    let choices = shown.choices;
    let scroll = choices.scroll;
    let sections = sections(
        list,
        choices.show.retrofit,
        shown.parts.rows.len(),
        shown.workshop,
    );
    let clip = Parent::Widget(body.button(
        Parent::Panel,
        CLEAR_SKIN,
        None,
        Target::List,
        Look::at(list.list),
    ));
    let up = |[left, top, width, row]: [i32; 4]| [left, top - scroll, width, row];
    let parts = shown.parts;
    let note = match parts.found {
        Some(found) => format!("{found} FOUND"),
        None => BUILT_IN.to_owned(),
    };
    let retrofit = sections.retrofit;
    section_head(
        body,
        clip,
        list,
        retrofit.map(|top| top - scroll),
        RETROFIT_TITLE,
        note,
    );
    for index in 0..ROWS {
        let row = parts.rows.get(index).filter(|_| retrofit.is_some());
        let coord = up(list.row(retrofit.unwrap_or(0), index));
        part_row(body, clip, places, height, (index, row), coord);
    }
    let workshop = shown.workshop;
    let workshop_top = sections.workshop;
    let note = workshop.map_or_else(String::new, |workshop| workshop.note.clone());
    section_head(
        body,
        clip,
        list,
        workshop_top.map(|top| top - scroll),
        WORKSHOP_TITLE,
        note,
    );
    let section = workshop_top.unwrap_or(0) - scroll;
    let message = workshop.and_then(|workshop| workshop.message.as_deref());
    let lines = message.map_or_else(Vec::new, |message| {
        card::wrap(message, MESSAGE_CHARS, MESSAGE_LINES)
    });
    body.label(
        clip,
        TEXT_FONT,
        LEFT,
        Look::at(ListPlaces::in_section(section, list.message))
            .colour(MUTED)
            .text(lines.join("\n"))
            .shown(message.is_some()),
    );
    body.button(
        clip,
        IDLE_BUTTON_SKIN,
        Some(BUTTON_FONT),
        Target::Retry,
        Look::at(ListPlaces::in_section(section, list.retry))
            .text(RETRY_TEXT)
            .shown(workshop.is_some_and(|workshop| workshop.retry)),
    );
    let (first, count) = rows_in_sight(list, &sections, workshop, scroll);
    let rows = workshop.map_or(&[][..], |workshop| &workshop.rows[..]);
    let row_places = item::row_places(height);
    for slot in 0..WORKSHOP_SLOTS {
        let row = rows.get(first + slot).filter(|_| slot < count);
        let coord = up(list.row(workshop_top.unwrap_or(0), first + slot));
        let picture = shown.pictures.thumbs[slot].as_ref();
        item_row(
            body,
            clip,
            places,
            &row_places,
            height,
            (slot, row, picture),
            coord,
        );
    }
    let thumb = list.thumb(sections.content, scroll);
    body.button(
        clip,
        PLAIN_SKIN,
        None,
        Target::Track,
        Look::at(list.track)
            .colour(SEARCH_FILL)
            .shown(thumb.is_some()),
    );
    body.fill(
        clip,
        Look::at(thumb.unwrap_or(list.track))
            .colour(YELLOW)
            .shown(thumb.is_some()),
    );
}

/// A section's title, the note beside it and the divider below, at `top` in the clip; hidden for `None`.
fn section_head(
    body: &mut Body,
    clip: Parent,
    list: &ListPlaces,
    top: Option<i32>,
    title: &str,
    note: String,
) {
    let shown = top.is_some();
    let top = top.unwrap_or(0);
    body.label(
        clip,
        NAME_FONT,
        LEFT,
        Look::at(ListPlaces::in_section(top, list.title))
            .colour(LABEL)
            .text(title)
            .shown(shown),
    );
    body.label(
        clip,
        LABEL_FONT,
        LEFT,
        Look::at(ListPlaces::in_section(top, list.note))
            .colour(LABEL)
            .text(note)
            .shown(shown),
    );
    body.fill(
        clip,
        Look::at(ListPlaces::in_section(top, list.divider))
            .colour(LINE_ON_BODY)
            .shown(shown),
    );
}

/// The RETROFIT row at `index`: the part's picture, name, one-line summary and tag. Hidden when `row` is `None`.
fn part_row(
    body: &mut Body,
    clip: Parent,
    places: &BodyPlaces,
    height: i32,
    (index, row): (usize, Option<&PartRow>),
    coord: [i32; 4],
) {
    let entry = row.map_or(&catalogue::ENTRIES[index], |row| catalogue::entry(row.part));
    let picked = row.is_some_and(|row| row.picked);
    let status = row.map_or(Status::On, |row| row.status);
    let fill = if picked { PICKED_ROW } else { ROW };
    let button = Parent::Widget(body.button(
        clip,
        PLAIN_SKIN,
        None,
        Target::Row(index),
        Look::at(coord).colour(fill).shown(row.is_some()),
    ));
    let thumb = places.row.thumb;
    let [_, _, width, thumb_height] = thumb;
    let picture = body::picture_places(
        [0, 0, width, thumb_height],
        places.row.thumb_pad,
        &entry.picture,
    );
    body.picture(
        button,
        thumb,
        &body::thumb_grid(height),
        picture,
        entry.picture.texture,
    );
    body.label(
        button,
        NAME_FONT,
        LEFT,
        Look::at(places.row.name)
            .colour(if picked { YELLOW } else { WHITE })
            .text(entry.name),
    );
    body.label(
        button,
        TEXT_FONT,
        LEFT,
        Look::at(places.row.line).colour(MUTED).text(entry.line),
    );
    let words = view::tag_text(status);
    let tag = body::row_tag(words.len(), height);
    body.tag(
        button,
        &Tag::new(tag, height, words, status == Status::On, fill),
    );
    frame(body, button, coord, height, picked);
}

/// The WORKSHOP row in `slot`: picture, title, author, the right-hand text, and a SKIN tag for skin items. Hidden when
/// `row` is `None`.
fn item_row(
    body: &mut Body,
    clip: Parent,
    places: &BodyPlaces,
    row_places: &ItemRowPlaces,
    height: i32,
    (slot, row, picture): (usize, Option<&ItemRow>, Option<&String>),
    coord: [i32; 4],
) {
    let picked = row.is_some_and(|row| row.picked);
    let skin = row.is_some_and(|row| row.skin);
    let fill = if picked { PICKED_ROW } else { ROW };
    let button = Parent::Widget(body.button(
        clip,
        PLAIN_SKIN,
        None,
        Target::WorkshopRow(slot),
        Look::at(coord).colour(fill).shown(row.is_some()),
    ));
    body.item_picture(
        button,
        places.row.thumb,
        &body::thumb_grid(height),
        row_places.thumb_icon,
        (picture, if picked { body::border(height) } else { 0 }),
    );
    let right = row.map_or("", |row| row.right.as_str());
    let tag = item::skin_tag(right.chars().count(), height);
    let mut name = row_places.name;
    if skin {
        name[2] = name[2].min(tag[0] - name[0] - body::border(height)).max(0);
    }
    body.label(
        button,
        NAME_FONT,
        LEFT,
        Look::at(name)
            .colour(if picked { YELLOW } else { WHITE })
            .text(row.map_or("", |row| row.title.as_str())),
    );
    body.label(
        button,
        TEXT_FONT,
        LEFT,
        Look::at(row_places.by)
            .colour(MUTED)
            .text(row.map_or_else(String::new, |row| by_line(&row.by))),
    );
    body.label(
        button,
        LABEL_FONT,
        RIGHT,
        Look::at(row_places.right).colour(MUTED).text(right),
    );
    body.tag(
        button,
        &Tag::new(tag, height, SKIN_TEXT, true, fill).shown(skin),
    );
    frame(body, button, coord, height, picked);
}

/// A row's yellow frame, shown while the row is selected.
fn frame(body: &mut Body, row: Parent, coord: [i32; 4], height: i32, picked: bool) {
    let [_, _, width, row_height] = coord;
    body.frame(
        row,
        [0, 0, width, row_height],
        body::border(height),
        &Look::at([0; 4]).colour(YELLOW).shown(picked),
    );
}
