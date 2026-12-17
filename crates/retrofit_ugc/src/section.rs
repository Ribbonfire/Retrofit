//! The MODS panel's Workshop section as text: the header, one row per item matching the search in the chosen order,
//! and the card of the selected item. Built purely from a finished reading, so the panel only has to lay it out.

use crate::card;
use crate::item::Item;
use crate::order::{self, Sort};
use crate::reading::Subscriptions;

/// What the section should show.
#[derive(Clone, Copy, Debug)]
pub struct Ask<'a> {
    /// The search, trimmed and lower case.
    pub query: &'a str,
    pub sort: Sort,
    /// The selected item. Its row and card show only while the search matches it.
    pub picked: Option<u64>,
    /// Unix seconds.
    pub now: u32,
    /// The card description's size: characters per line, and lines.
    pub description: (usize, usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// "7 SUBSCRIBED": all items read, regardless of the search.
    pub count: String,
    /// The sort note shown next to the count.
    pub note: &'static str,
    pub rows: Vec<Row>,
    /// `None` while the selected item is not shown.
    pub card: Option<Card>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: u64,
    pub title: String,
    pub by: String,
    /// The right-hand text: a relative time, or the value the order sorts by.
    pub right: String,
    /// The item is a Retrofit skin (it has the SKIN tag).
    pub skin: bool,
    pub picked: bool,
    pub preview_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub id: u64,
    pub title: String,
    pub by: String,
    pub skin: bool,
    pub subscribed: String,
    pub updated: String,
    pub size: String,
    pub subscribers: String,
    pub rating: String,
    pub description: Vec<String>,
    pub preview_url: Option<String>,
}

/// Builds the section for `found` as `ask` requests. `skin` tells whether a Workshop id is a Retrofit skin.
pub fn section(found: &Subscriptions, ask: &Ask<'_>, skin: impl Fn(u64) -> bool) -> Section {
    let shown = order::shown(&found.items, &found.authors, ask.query, ask.sort);
    Section {
        count: format!("{} SUBSCRIBED", found.items.len()),
        note: ask.sort.note(),
        rows: shown
            .iter()
            .map(|item| Row {
                id: item.id,
                title: item.title.clone(),
                by: by(found, item),
                right: right(item, ask),
                skin: skin(item.id),
                picked: ask.picked == Some(item.id),
                preview_url: item.preview_url.clone(),
            })
            .collect(),
        card: ask
            .picked
            .and_then(|id| shown.iter().find(|item| item.id == id))
            .map(|item| {
                let (width, lines) = ask.description;
                Card {
                    id: item.id,
                    title: item.title.clone(),
                    by: by(found, item),
                    skin: skin(item.id),
                    subscribed: card::date(item.subscribed),
                    updated: card::date(item.updated),
                    size: card::size(item.file_size),
                    subscribers: card::subscribers(item),
                    rating: card::rating(item),
                    description: card::wrap(&card::plain(&item.description), width, lines),
                    preview_url: item.preview_url.clone(),
                }
            }),
    }
}

/// The author's name, or their Steam ID while Steam has no name for them.
fn by(found: &Subscriptions, item: &Item) -> String {
    found
        .authors
        .get(&item.owner)
        .cloned()
        .unwrap_or_else(|| item.owner.to_string())
}

/// The row's right-hand text: the value the order sorts by, or when the player subscribed.
fn right(item: &Item, ask: &Ask<'_>) -> String {
    match ask.sort {
        Sort::MostPopular => item
            .subscriptions
            .map_or_else(|| card::NONE.to_owned(), order::short_count),
        Sort::TopRated => card::rating(item),
        Sort::RecentlyUpdated => order::ago(item.updated, ask.now),
        Sort::Subscribed | Sort::Name => order::ago(item.subscribed, ask.now),
    }
}

#[cfg(test)]
mod tests;
