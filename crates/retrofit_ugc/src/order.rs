//! Which subscribed items the MODS panel's Workshop section shows, and in what order. The search matches an item's
//! title or its author's name; then one of the sort menu's five orders applies. Every sort is stable, so ties keep
//! Steam's own order (newest subscription first).
//!
//! Also formats the right-hand side of a row: a relative time, or the subscriber count under "Most popular".

use std::cmp::Reverse;
use std::collections::HashMap;

use crate::item::Item;

/// How the Workshop section is sorted, in menu order. The first is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Subscribed,
    RecentlyUpdated,
    MostPopular,
    TopRated,
    Name,
}

impl Sort {
    pub const ALL: [Self; 5] = [
        Self::Subscribed,
        Self::RecentlyUpdated,
        Self::MostPopular,
        Self::TopRated,
        Self::Name,
    ];

    /// The menu entry.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Subscribed => "Subscribed",
            Self::RecentlyUpdated => "Recently updated",
            Self::MostPopular => "Most popular",
            Self::TopRated => "Top rated",
            Self::Name => "Name A-Z",
        }
    }

    /// The order as the section header shows it, in capitals like the game's own labels.
    pub const fn note(self) -> &'static str {
        match self {
            Self::Subscribed => "NEWEST SUBSCRIPTIONS FIRST",
            Self::RecentlyUpdated => "RECENTLY UPDATED FIRST",
            Self::MostPopular => "MOST POPULAR FIRST",
            Self::TopRated => "TOP RATED FIRST",
            Self::Name => "BY NAME",
        }
    }
}

/// The items matching `query`, sorted by `sort`. `query` must already be trimmed and lower case; an empty one matches
/// every item. Items whose author has no name yet match on the title only.
pub fn shown<'a>(
    items: &'a [Item],
    authors: &HashMap<u64, String>,
    query: &str,
    sort: Sort,
) -> Vec<&'a Item> {
    let mut found: Vec<&Item> = items
        .iter()
        .filter(|item| {
            query.is_empty()
                || item.title.to_lowercase().contains(query)
                || authors
                    .get(&item.owner)
                    .is_some_and(|name| name.to_lowercase().contains(query))
        })
        .collect();
    match sort {
        Sort::Subscribed => found.sort_by_key(|item| Reverse(item.subscribed)),
        Sort::RecentlyUpdated => found.sort_by_key(|item| Reverse(item.updated)),
        // `None` sorts below every count, so items without one go last.
        Sort::MostPopular => found.sort_by_key(|item| Reverse(item.subscriptions)),
        // Unvoted items last, then by Steam's score, then by number of votes.
        Sort::TopRated => found.sort_by(|a, b| {
            (votes(b) > 0)
                .cmp(&(votes(a) > 0))
                .then(b.score.total_cmp(&a.score))
                .then(votes(b).cmp(&votes(a)))
        }),
        Sort::Name => found.sort_by_cached_key(|item| item.title.to_lowercase()),
    }
    found
}

fn votes(item: &Item) -> u64 {
    u64::from(item.votes_up) + u64::from(item.votes_down)
}

const MINUTE: u32 = 60;
const HOUR: u32 = 60 * MINUTE;
const DAY: u32 = 24 * HOUR;
const WEEK: u32 = 7 * DAY;
const MONTH: u32 = 30 * DAY;
const YEAR: u32 = 365 * DAY;

/// The time from `then` to `now` (Unix seconds) in the style of Steam's pages: "2 days ago". A `then` in the future,
/// from a wrong clock, gives "just now".
pub fn ago(then: u32, now: u32) -> String {
    let past = now.saturating_sub(then);
    let (count, unit) = match past {
        _ if past < MINUTE => return "just now".to_owned(),
        _ if past < HOUR => (past / MINUTE, "minute"),
        _ if past < DAY => (past / HOUR, "hour"),
        _ if past < WEEK => (past / DAY, "day"),
        _ if past < MONTH => (past / WEEK, "week"),
        _ if past < YEAR => (past / MONTH, "month"),
        _ => (past / YEAR, "year"),
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural} ago")
}

/// A count as a row shows it: exact below a thousand, otherwise thousands or millions to one decimal ("12.4K",
/// "1.0M"). Rounds down, so it never overstates.
pub fn short_count(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..1_000_000 => tenths(count / 100, "K"),
        _ => tenths(count / 100_000, "M"),
    }
}

fn tenths(tenths: u64, unit: &str) -> String {
    format!("{}.{}{unit}", tenths / 10, tenths % 10)
}

#[cfg(test)]
mod tests;
