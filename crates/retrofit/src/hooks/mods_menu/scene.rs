//! Derives what the open panel shows from the player's choices: the RETROFIT section, the WORKSHOP section, and which
//! single card is shown, a part's or an item's. Pure, so it runs inside `catch_unwind`.
//!
//! The card shows the selected item if the search and visible sections still include it, else the selected part, else
//! the first visible part, else the first visible item, else nothing.

use retrofit_ugc::order::Sort;

use super::layout::list::WORKSHOP_SLOTS;
use super::view::{self, View};
use super::workshop::{self, WorkshopView};
use crate::features::Part;
use crate::hooks::part_switches::Status;
use crate::subscriptions::Snapshot;

/// What the card shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Part(Part),
    Item(u64),
}

/// The sections the list shows; at least one always is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Show {
    pub retrofit: bool,
    pub workshop: bool,
}

impl Default for Show {
    fn default() -> Self {
        Self {
            retrofit: true,
            workshop: true,
        }
    }
}

impl Show {
    /// Toggles RETROFIT (if `retrofit`) or WORKSHOP, unless that would hide both.
    pub fn toggled(self, retrofit: bool) -> Self {
        let next = if retrofit {
            Self {
                retrofit: !self.retrofit,
                ..self
            }
        } else {
            Self {
                workshop: !self.workshop,
                ..self
            }
        };
        if next.retrofit || next.workshop {
            next
        } else {
            self
        }
    }
}

/// The player's choices in the panel, kept between frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choices {
    pub query: String,
    pub picked: Option<Pick>,
    pub show: Show,
    pub sort: Sort,
    pub menu_open: bool,
    /// The item whose UNSUBSCRIBE awaits a confirming second click.
    pub confirming: Option<u64>,
    /// Seconds until a second click counts.
    pub confirm_in: f32,
    /// The list's scroll offset, in pixels.
    pub scroll: i32,
    /// The scroll bar drag most recently tracked.
    pub grab: Option<Grab>,
    /// The item each WORKSHOP slot showed when last drawn, which is what a click on the slot selects.
    pub slots: [Option<u64>; WORKSHOP_SLOTS],
}

/// A scroll bar drag: its gesture id (`clicks::Drag::gesture`) and the scroll offset it started from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grab {
    pub gesture: u32,
    pub scroll: i32,
}

impl Choices {
    /// The choices for a newly created panel: empty search, scrolled to the top, nothing selected or open. Visible
    /// sections and sort order carry over.
    pub fn for_new_panel(&self) -> Self {
        Self {
            show: self.show,
            sort: self.sort,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scene {
    /// The RETROFIT section, with no rows and no card while it is hidden.
    pub parts: View,
    pub workshop: Option<WorkshopView>,
    /// What the card shows.
    pub picked: Option<Pick>,
}

/// The scene for `choices` at `now` (Unix seconds), with part states from `status`, Workshop data from `snapshot`, and
/// `skin` identifying community skin items.
pub fn scene(
    choices: &Choices,
    now: u32,
    status: impl Fn(Part) -> Status,
    snapshot: &Snapshot,
    skin: impl Fn(u64) -> bool,
) -> Scene {
    let query = view::normalized(&choices.query);
    let workshop_for = |picked| {
        choices.show.workshop.then(|| {
            let ask = workshop::Ask {
                query: &query,
                sort: choices.sort,
                picked,
                confirming: choices.confirming,
                now,
            };
            workshop::view(snapshot, &ask, &skin)
        })
    };
    let (part, item) = match choices.picked {
        Some(Pick::Part(part)) => (Some(part), None),
        Some(Pick::Item(item)) => (None, Some(item)),
        None => (None, None),
    };
    let mut workshop = workshop_for(item);
    let mut parts = view::view(&query, part, status);
    if !choices.show.retrofit {
        parts.rows.clear();
        parts.card = None;
    }
    let item_shown = workshop
        .as_ref()
        .and_then(|shown| shown.card.as_ref())
        .map(|card| card.card.id);
    let first_item = workshop
        .as_ref()
        .and_then(|shown| shown.rows.first())
        .map(|row| row.id);
    let picked = match (item_shown, parts.card) {
        (Some(item), _) => {
            parts.card = None;
            parts.rows.iter_mut().for_each(|row| row.picked = false);
            Some(Pick::Item(item))
        }
        (None, Some(card)) => Some(Pick::Part(card.part)),
        (None, None) => first_item.map(|item| {
            workshop = workshop_for(Some(item));
            Pick::Item(item)
        }),
    };
    Scene {
        parts,
        workshop,
        picked,
    }
}

#[cfg(test)]
mod tests;
