//! A full read of the player's subscriptions for the log and the MODS panel: the listing, then the authors' names.
//! A name Steam has not fetched within [`NAMES_WAIT_MS`] of the listing's end is left out, and the caller shows that
//! author by Steam ID.

use std::collections::HashMap;

use crate::item::Item;
use crate::listing::{Listing, Progress};
use crate::names::Names;
use crate::steam::Steam;

pub const NAMES_WAIT_MS: u64 = 10_000;
/// The shorter wait used when an earlier reading's names are passed in: an author Steam could not name then may never
/// get a name.
pub const NAMES_WAIT_AGAIN_MS: u64 = 2_000;

/// A finished reading.
#[derive(Clone, Debug, PartialEq)]
pub struct Subscriptions {
    pub items: Vec<Item>,
    /// Results Steam counted but returned no readable item for.
    pub unread: u32,
    /// Steam's count of the query's results.
    pub total: u32,
    /// The Steam client's own count of the player's subscriptions in this game.
    pub counted: Option<u32>,
    /// When the listing ended, on the caller's clock.
    pub listed_ms: u64,
    /// Author names by Steam ID.
    pub authors: HashMap<u64, String>,
}

#[derive(Debug)]
pub struct Reading {
    stage: Stage,
    /// Names from an earlier reading, moved into the result when the listing ends.
    known: HashMap<u64, String>,
    names_wait_ms: u64,
}

#[derive(Debug)]
enum Stage {
    Listing(Listing),
    Naming { found: Subscriptions, names: Names },
    Done(Subscriptions),
    Failed(String),
}

#[derive(Debug, PartialEq)]
pub enum Read<'a> {
    Waiting,
    Done(&'a Subscriptions),
    Failed(&'a str),
}

impl Reading {
    /// Sends the listing's first query at `now_ms`. `known` holds the author names from an earlier reading, if any.
    pub fn start(steam: &mut impl Steam, known: HashMap<u64, String>, now_ms: u64) -> Self {
        Self {
            stage: Stage::Listing(Listing::start(steam, now_ms)),
            names_wait_ms: if known.is_empty() {
                NAMES_WAIT_MS
            } else {
                NAMES_WAIT_AGAIN_MS
            },
            known,
        }
    }

    /// Advances the reading at `now_ms`: one poll of the page in flight, or one round of name lookups.
    pub fn step(&mut self, steam: &mut impl Steam, now_ms: u64) -> Read<'_> {
        let stage = std::mem::replace(
            &mut self.stage,
            Stage::Failed("stopped by a panic".to_owned()),
        );
        self.stage = match stage {
            Stage::Listing(mut listing) => match listing.step(steam, now_ms) {
                Progress::Waiting => Stage::Listing(listing),
                Progress::Failed(why) => Stage::Failed(why.to_owned()),
                Progress::Done {
                    items,
                    unread,
                    total,
                } => Stage::Naming {
                    found: Subscriptions {
                        items: items.to_vec(),
                        unread,
                        total,
                        counted: steam.subscribed_count(),
                        listed_ms: now_ms,
                        authors: std::mem::take(&mut self.known),
                    },
                    names: Names::default(),
                },
            },
            Stage::Naming {
                mut found,
                mut names,
            } => {
                let mut all_named = true;
                for item in &found.items {
                    if found.authors.contains_key(&item.owner) {
                        continue;
                    }
                    match names.get(steam, item.owner, now_ms) {
                        Some(name) => {
                            found.authors.insert(item.owner, name.to_owned());
                        }
                        None => all_named = false,
                    }
                }
                if all_named || now_ms.saturating_sub(found.listed_ms) >= self.names_wait_ms {
                    Stage::Done(found)
                } else {
                    Stage::Naming { found, names }
                }
            }
            ended => ended,
        };
        self.progress()
    }

    pub fn progress(&self) -> Read<'_> {
        match &self.stage {
            Stage::Listing(_) | Stage::Naming { .. } => Read::Waiting,
            Stage::Done(found) => Read::Done(found),
            Stage::Failed(why) => Read::Failed(why),
        }
    }
}

#[cfg(test)]
mod tests;
