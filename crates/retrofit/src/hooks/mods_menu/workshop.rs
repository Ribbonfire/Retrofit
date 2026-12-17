//! The MODS panel's view of the Workshop: the WORKSHOP section's note, its rows or a message in their place, and the
//! selected item's card. Derived from the current `subscriptions` snapshot, the search, the sort order and the
//! selection. Pure, so it runs inside `catch_unwind`; the row and card text comes from `retrofit_ugc::section`.

use retrofit_ugc::card;
use retrofit_ugc::order::Sort;
use retrofit_ugc::section::{self, Card, Row};

use super::layout::item::{
    DESCRIPTION_CHARS, DESCRIPTION_LINES, ROW_TITLE_CHARS, SKIN_ROW_TITLE_CHARS, TITLE_CHARS,
};
use crate::subscriptions::{Listing, Snapshot};

const READING: &str = "Reading your subscriptions from Steam...";
const NONE_SUBSCRIBED: &str = "No subscriptions yet: WORKSHOP opens the Steam Workshop.";
const NONE_FOUND: &str = "No subscription matches the search.";

/// The parameters for the section.
#[derive(Clone, Copy, Debug)]
pub struct Ask<'a> {
    /// The search, trimmed and lower-cased.
    pub query: &'a str,
    pub sort: Sort,
    pub picked: Option<u64>,
    /// The item whose UNSUBSCRIBE awaits a confirming second click.
    pub confirming: Option<u64>,
    /// Unix seconds.
    pub now: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkshopView {
    /// The note beside the section's title.
    pub note: String,
    /// The message shown instead of rows while there are none, and whether RETRY appears below it.
    pub message: Option<String>,
    pub retry: bool,
    pub rows: Vec<Row>,
    pub card: Option<ItemCard>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemCard {
    pub card: Card,
    /// The player's vote once Steam has reported it: up, down, or none.
    pub vote: Option<Option<bool>>,
    /// A vote or unsubscribe request for the item is in flight.
    pub busy: bool,
    /// Its UNSUBSCRIBE awaits a confirming second click.
    pub confirming: bool,
}

/// The section for `snapshot` as `ask` specifies; `skin` identifies community skin items by Workshop id.
pub fn view(snapshot: &Snapshot, ask: &Ask<'_>, skin: impl Fn(u64) -> bool) -> WorkshopView {
    let found = match &snapshot.listing {
        Listing::Reading => return message("READING", READING, false),
        Listing::Failed(why) => return message("OFFLINE", why, true),
        Listing::Ready(found) => found,
    };
    let shown = section::section(
        found,
        &section::Ask {
            query: ask.query,
            sort: ask.sort,
            picked: ask.picked,
            now: ask.now,
            description: (DESCRIPTION_CHARS, DESCRIPTION_LINES),
        },
        skin,
    );
    let count = found.items.len();
    let note = if ask.query.is_empty() {
        format!("{} | {}", shown.count, shown.note)
    } else {
        format!("{} FOUND | {}", shown.rows.len(), shown.count)
    };
    let message = match (count, shown.rows.len()) {
        (0, _) => Some(NONE_SUBSCRIBED.to_owned()),
        (_, 0) => Some(NONE_FOUND.to_owned()),
        _ => None,
    };
    WorkshopView {
        note,
        message,
        retry: false,
        card: shown.card.map(|mut card| {
            card.title = one_line(&card.title, TITLE_CHARS);
            ItemCard {
                vote: snapshot.votes.get(&card.id).copied(),
                busy: snapshot.busy.contains(&card.id),
                confirming: ask.confirming == Some(card.id),
                card,
            }
        }),
        rows: shown
            .rows
            .into_iter()
            .map(|mut row| {
                let chars = if row.skin {
                    SKIN_ROW_TITLE_CHARS
                } else {
                    ROW_TITLE_CHARS
                };
                row.title = one_line(&row.title, chars);
                row
            })
            .collect(),
    }
}

/// The section while there is no list: its note, and the reason in place of the rows.
fn message(note: &str, why: &str, retry: bool) -> WorkshopView {
    WorkshopView {
        note: note.to_owned(),
        message: Some(why.to_owned()),
        retry,
        rows: Vec::new(),
        card: None,
    }
}

/// Truncates `text` to one line of `chars` characters, ending with an ellipsis if cut.
fn one_line(text: &str, chars: usize) -> String {
    card::wrap(text, chars, 1)
        .into_iter()
        .next()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
