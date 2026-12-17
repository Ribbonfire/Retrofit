//! The Workshop side of the MODS panel, over one Steam client: reading the player's subscriptions, the player's vote
//! on an item, casting a new vote, unsubscribing and opening a page in the overlay. Every Steam call is a poll on the
//! game's thread, made from `step` once a frame or from `ask`; nothing here blocks.

use std::collections::HashMap;
use std::sync::Arc;

use retrofit_ugc::reading::{Read, Reading, Subscriptions};
use retrofit_ugc::request::{Answer, Kind, Request};
use retrofit_ugc::steam::{self, Polled, Steam, Vote};

/// The game's Workshop front page, which the panel's WORKSHOP button opens.
pub const WORKSHOP_URL: &str = "https://steamcommunity.com/app/387990/workshop/";
const OVERLAY_OFF: &str = "Turn the Steam overlay on to open the Workshop";

/// The state of the subscription list.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Listing {
    #[default]
    Reading,
    /// Why there is no list, as the panel shows it.
    Failed(String),
    Ready(Arc<Subscriptions>),
}

/// What the panel knows about the Workshop in this frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub listing: Listing,
    /// The player's vote on each item queried: up, down, or none.
    pub votes: HashMap<u64, Option<bool>>,
    /// Items with a vote or an unsubscribe in flight.
    pub busy: Vec<u64>,
    /// Why the player's last request failed; cleared by the next request.
    pub note: Option<String>,
}

/// A request from the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Read the list again; the current one stays until the new one arrives.
    Reread,
    /// Query the player's vote on the item, unless it is known or already being queried.
    Vote(u64),
    /// Vote up (`true`) or down.
    SetVote(u64, bool),
    Unsubscribe(u64),
    /// Open the item's page in the overlay.
    OpenItem(u64),
    /// Open the Workshop's front page in the overlay.
    OpenWorkshop,
}

pub struct Service<S> {
    steam: S,
    /// Whether to start a reading once none is in progress.
    due: bool,
    /// The reading in progress and when it started.
    reading: Option<(Reading, u64)>,
    listing: Listing,
    /// Whether a list has been logged; only the first one is.
    said: bool,
    /// For each item unsubscribed in this run, when the player had subscribed to it. A list showing the item with that
    /// date predates the unsubscribe; one showing another date means the player subscribed again.
    unsubscribed: HashMap<u64, u32>,
    votes: HashMap<u64, Option<bool>>,
    requests: Vec<Request>,
    note: Option<String>,
}

impl<S: Steam> Service<S> {
    pub fn new(steam: S) -> Self {
        Self {
            steam,
            due: true,
            reading: None,
            listing: Listing::Reading,
            said: false,
            unsubscribed: HashMap::new(),
            votes: HashMap::new(),
            requests: Vec::new(),
            note: None,
        }
    }

    /// Advances everything in progress by one step at `now_ms`; returns log lines for what finished.
    pub fn step(&mut self, now_ms: u64) -> Vec<String> {
        let mut lines = Vec::new();
        if self.reading.is_none() && std::mem::take(&mut self.due) {
            let known = match &self.listing {
                Listing::Ready(list) => list.authors.clone(),
                _ => HashMap::new(),
            };
            self.reading = Some((Reading::start(&mut self.steam, known, 0), now_ms));
        }
        if let Some((reading, started)) = &mut self.reading {
            let at = now_ms.saturating_sub(*started);
            let ended = match reading.step(&mut self.steam, at) {
                Read::Waiting => None,
                Read::Failed(why) => Some(Err((why.to_owned(), at))),
                Read::Done(found) => Some(Ok(found.clone())),
            };
            match ended {
                None => {}
                Some(Err((why, at))) => {
                    lines.push(format!("workshop list: failed after {at} ms: {why}"));
                    // With a reread pending, the next step reads again and the panel keeps its listing.
                    if !self.due && !matches!(self.listing, Listing::Ready(_)) {
                        self.listing = Listing::Failed(format!("Steam gave no list: {why}"));
                    }
                    self.reading = None;
                }
                Some(Ok(mut found)) => {
                    if !self.said {
                        self.said = true;
                        lines.extend(super::lines(&found));
                    }
                    found
                        .items
                        .retain(|item| self.unsubscribed.get(&item.id) != Some(&item.subscribed));
                    self.listing = Listing::Ready(Arc::new(found));
                    self.reading = None;
                }
            }
        }
        for request in std::mem::take(&mut self.requests) {
            match request.poll(&mut self.steam, now_ms) {
                Polled::Pending => self.requests.push(request),
                Polled::Done(answer) => lines.extend(self.answered(&request, answer)),
                Polled::Failed(why) => lines.push(self.failed(&request, &why)),
            }
        }
        lines
    }

    /// Carries out `ask` at `now_ms`; returns its log lines.
    pub fn ask(&mut self, ask: Ask, now_ms: u64) -> Vec<String> {
        self.note = None;
        let send = match ask {
            Ask::Reread => {
                self.due = true;
                if matches!(self.listing, Listing::Failed(_)) {
                    self.listing = Listing::Reading;
                }
                None
            }
            Ask::Vote(item) => (!self.votes.contains_key(&item)
                && !self.asking(item, |kind| kind == Kind::GetVote))
            .then_some((item, Kind::GetVote)),
            Ask::SetVote(item, up) => (self.votes.get(&item) != Some(&Some(up))
                && !self.asking(item, |kind| matches!(kind, Kind::SetVote { .. })))
            .then_some((item, Kind::SetVote { up })),
            Ask::Unsubscribe(item) => (!self.asking(item, |kind| kind == Kind::Unsubscribe))
                .then_some((item, Kind::Unsubscribe)),
            Ask::OpenItem(item) => {
                if steam::open_in_workshop(&mut self.steam, item).is_err() {
                    self.note = Some(OVERLAY_OFF.to_owned());
                }
                None
            }
            Ask::OpenWorkshop => {
                if self.steam.overlay_enabled() {
                    self.steam.open_page(WORKSHOP_URL);
                } else {
                    self.note = Some(OVERLAY_OFF.to_owned());
                }
                None
            }
        };
        let Some((item, kind)) = send else {
            return Vec::new();
        };
        match Request::send(&mut self.steam, item, kind, now_ms) {
            Ok(request) => {
                self.requests.push(request);
                Vec::new()
            }
            Err(why) => {
                if kind != Kind::GetVote {
                    self.note = Some(format!("Steam refused it: {why}"));
                }
                vec![format!("workshop: {why}")]
            }
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            listing: self.listing.clone(),
            votes: self.votes.clone(),
            busy: (self.requests.iter())
                .filter(|request| request.kind != Kind::GetVote)
                .map(|request| request.item)
                .collect(),
            note: self.note.clone(),
        }
    }

    fn asking(&self, item: u64, kind: impl Fn(Kind) -> bool) -> bool {
        (self.requests.iter()).any(|request| request.item == item && kind(request.kind))
    }

    fn answered(&mut self, request: &Request, answer: Answer) -> Option<String> {
        let item = request.item;
        match (request.kind, answer) {
            // A vote cast after the query was sent is newer than this answer, so it wins.
            (Kind::GetVote, Answer::Vote(vote)) => {
                self.votes.entry(item).or_insert(vote_of(vote));
                None
            }
            (Kind::SetVote { up }, Answer::Done) => {
                self.votes.insert(item, Some(up));
                let way = if up { "up" } else { "down" };
                Some(format!("workshop: voted {way} on item {item}"))
            }
            (Kind::Unsubscribe, Answer::Done) => {
                if let Listing::Ready(found) = &self.listing {
                    let mut left = Subscriptions::clone(found);
                    let gone = left.items.extract_if(.., |listed| listed.id == item);
                    self.unsubscribed
                        .extend(gone.map(|listed| (listed.id, listed.subscribed)));
                    self.listing = Listing::Ready(Arc::new(left));
                }
                self.votes.remove(&item);
                Some(format!(
                    "workshop: unsubscribed from item {item}; Steam removes its files after the game quits"
                ))
            }
            (kind, answer) => Some(format!(
                "workshop: item {item}'s {kind:?} answered {answer:?}"
            )),
        }
    }

    fn failed(&mut self, request: &Request, why: &str) -> String {
        match request.kind {
            Kind::GetVote => {
                self.votes.entry(request.item).or_insert(None);
            }
            Kind::SetVote { .. } => self.note = Some(format!("The vote did not go through: {why}")),
            Kind::Unsubscribe => {
                self.note = Some(format!("The unsubscribe did not go through: {why}"));
            }
        }
        format!("workshop: {why}")
    }
}

/// A vote as the panel shows it: up, down, or none.
fn vote_of(vote: Vote) -> Option<bool> {
    if vote.up {
        Some(true)
    } else if vote.down {
        Some(false)
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
