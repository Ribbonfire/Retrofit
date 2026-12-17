//! The MODS panel's view of Retrofit's parts, derived from the search text, the selected part and each part's state.
//! Pure, so it runs inside `catch_unwind`; it is compared between frames so widgets only change when it does.

use retrofit_ugc::order::Sort;

use super::catalogue;
use crate::features::Part;
use crate::hooks::part_switches::Status;

/// The most search characters that are matched; the rest is ignored.
pub const MOST_QUERY_CHARS: usize = 64;

/// The RETROFIT rows and the part card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// The parts matching the search, in `Part::ALL` order.
    pub rows: Vec<Row>,
    /// The number of matches while a search is active.
    pub found: Option<usize>,
    /// The selected part's card; `None` when no part matches.
    pub card: Option<Card>,
    /// The footer note while a part is waiting for a restart.
    pub note: Option<String>,
    /// Whether every part is set to on, as DEFAULT sets them, regardless of the search.
    pub all_on: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub part: Part,
    /// The part's state, shown in its tag.
    pub status: Status,
    pub picked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    pub part: Part,
    pub status: Status,
}

/// What a click in the panel landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The RETROFIT row at this index of `View::rows`.
    Row(usize),
    On,
    Off,
    Default,
    /// The list area around the rows, which takes wheel input; clicking it does nothing.
    List,
    /// The scroll bar; clicking or dragging it scrolls the list.
    Track,
    /// The WORKSHOP row in this slot (`layout::list::WORKSHOP_SLOTS`).
    WorkshopRow(usize),
    /// RETRY under the WORKSHOP message when the list could not be read.
    Retry,
    /// The show/sort button, which opens the menu.
    SortMenu,
    /// The open menu's background around its choices, where a click does nothing.
    Menu,
    ShowRetrofit,
    ShowWorkshop,
    SortBy(Sort),
    /// WORKSHOP beside the search, which opens the Workshop front page.
    OpenWorkshop,
    /// An item card's buttons.
    Like,
    Dislike,
    Unsubscribe,
    OpenItem,
    /// The Outfit card's COMMUNITY SKINS tag.
    Skins,
}

/// The result of a click on a part's row or card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Pick(Part),
    Switch(Part, bool),
    AllOn,
}

/// The view for `query`, keeping `picked` selected while it matches and otherwise selecting the first match, with part
/// states from `status`.
pub fn view(query: &str, picked: Option<Part>, status: impl Fn(Part) -> Status) -> View {
    let query = normalized(query);
    let shown: Vec<Part> = Part::ALL
        .into_iter()
        .filter(|&part| matches(&query, part))
        .collect();
    let picked = picked
        .filter(|part| shown.contains(part))
        .or_else(|| shown.first().copied());
    let statuses: Vec<(Part, Status)> = Part::ALL
        .into_iter()
        .map(|part| (part, status(part)))
        .collect();
    let status_of = |part: Part| {
        statuses
            .iter()
            .find_map(|&(of, status)| (of == part).then_some(status))
            .unwrap_or(Status::On)
    };
    View {
        rows: shown
            .iter()
            .map(|&part| Row {
                part,
                status: status_of(part),
                picked: Some(part) == picked,
            })
            .collect(),
        found: (!query.is_empty()).then_some(shown.len()),
        card: picked.map(|part| Card {
            part,
            status: status_of(part),
        }),
        all_on: statuses.iter().all(|&(_, status)| is_set_on(status)),
        note: note(&statuses),
    }
}

/// What a click on `target` does in `view`. `None` for a click that changes nothing (the switch is already set, or the
/// row is already selected or no longer listed) or that is not on a part's row or card.
pub fn event(target: Target, view: &View) -> Option<Event> {
    let card = view.card.as_ref();
    match target {
        Target::Row(index) => view
            .rows
            .get(index)
            .filter(|row| !row.picked)
            .map(|row| Event::Pick(row.part)),
        Target::On => card
            .filter(|card| !is_set_on(card.status))
            .map(|card| Event::Switch(card.part, true)),
        Target::Off => card
            .filter(|card| is_set_on(card.status))
            .map(|card| Event::Switch(card.part, false)),
        Target::Default => (!view.all_on).then_some(Event::AllOn),
        _ => None,
    }
}

/// A row's tag text, in capitals like the game's own tags.
pub const fn tag_text(status: Status) -> &'static str {
    match status {
        Status::On => "ON",
        Status::Off => "OFF",
        Status::OffAfterRestart => "OFF AFTER RESTART",
        Status::OnAfterRestart => "ON AFTER RESTART",
    }
}

pub const fn status_text(status: Status) -> &'static str {
    match status {
        Status::On => "On",
        Status::Off => "Off",
        Status::OffAfterRestart => "Off after restart",
        Status::OnAfterRestart => "On after restart",
    }
}

/// Whether a part in `status` is set to on, now or from the next start.
pub const fn is_set_on(status: Status) -> bool {
    matches!(status, Status::On | Status::OnAfterRestart)
}

/// The search as matched: trimmed, lower-cased, and at most `MOST_QUERY_CHARS` characters.
pub fn normalized(query: &str) -> String {
    query
        .trim()
        .chars()
        .take(MOST_QUERY_CHARS)
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether `part`'s name or summary line contains the normalized `query`; an empty search matches every part.
fn matches(query: &str, part: Part) -> bool {
    let entry = catalogue::entry(part);
    query.is_empty()
        || [entry.name, entry.line]
            .iter()
            .any(|text| text.to_lowercase().contains(query))
}

/// The footer note: which part changes after a restart and in which direction, or that several do.
fn note(statuses: &[(Part, Status)]) -> Option<String> {
    let waiting: Vec<(Part, Status)> = statuses
        .iter()
        .copied()
        .filter(|&(_, status)| matches!(status, Status::OffAfterRestart | Status::OnAfterRestart))
        .collect();
    match waiting[..] {
        [] => None,
        [(part, status)] => {
            let way = if status == Status::OnAfterRestart {
                "on"
            } else {
                "off"
            };
            Some(format!(
                "{} turns {way} after a restart.",
                catalogue::entry(part).name
            ))
        }
        _ => Some("Changes apply after a restart.".to_owned()),
    }
}

#[cfg(test)]
mod tests;
