//! The player's subscribed items, newest subscription first.
//!
//! Pages of [`PAGE_ITEMS`] are queried one at a time, each after the previous one has arrived, until a page comes
//! back empty, the pages read cover Steam's total, or [`MAX_PAGES`] is reached. A short page does not end the
//! listing while the total says there is more: Steam does not document whether it drops unreadable items from a
//! page. Each query is released as soon as its page is read or fails, so no query stays open between steps. A page
//! not answered within [`PAGE_WAIT_MS`], or one claiming more results than a page holds, fails the listing.

use crate::item::Item;
use crate::steam::{Call, Polled, Query, Steam};

/// Steam's `kNumUGCResultsPerPage`.
pub const PAGE_ITEMS: u32 = 50;
/// 2,000 items, far more than anyone subscribes to in one game.
pub const MAX_PAGES: u32 = 40;
pub const PAGE_WAIT_MS: u64 = 30_000;

#[derive(Debug)]
pub struct Listing {
    state: State,
    items: Vec<Item>,
    /// Results Steam counted on its pages but returned no readable item for.
    unread: u32,
    /// The query's total as reported with the last page read.
    total: u32,
}

#[derive(Debug, PartialEq)]
enum State {
    Waiting {
        account: u32,
        page: u32,
        query: Query,
        call: Call,
        since_ms: u64,
    },
    Done,
    Failed(String),
}

#[derive(Debug, PartialEq)]
pub enum Progress<'a> {
    Waiting,
    /// `total` is Steam's count of the query's results. It exceeds `items` plus `unread` when the listing stopped at
    /// [`MAX_PAGES`] or Steam returned fewer results than it counted.
    Done {
        items: &'a [Item],
        unread: u32,
        total: u32,
    },
    Failed(&'a str),
}

impl Listing {
    /// Sends the first page's query at `now_ms`.
    pub fn start(steam: &mut impl Steam, now_ms: u64) -> Self {
        let state = match steam.account() {
            Some(account) => send(steam, account, 1, now_ms),
            None => State::Failed("Steam has no player yet".to_owned()),
        };
        Self {
            state,
            items: Vec::new(),
            unread: 0,
            total: 0,
        }
    }

    /// Polls the page in flight once and reads it if it has arrived.
    pub fn step(&mut self, steam: &mut impl Steam, now_ms: u64) -> Progress<'_> {
        if let State::Waiting {
            account,
            page,
            query,
            call,
            since_ms,
        } = self.state
        {
            self.state = match steam.poll_page(call) {
                Polled::Pending if now_ms.saturating_sub(since_ms) < PAGE_WAIT_MS => {
                    return Progress::Waiting;
                }
                Polled::Pending => {
                    steam.release(query);
                    State::Failed(format!(
                        "page {page}: no answer in {} s",
                        PAGE_WAIT_MS / 1000
                    ))
                }
                Polled::Failed(why) => {
                    steam.release(query);
                    State::Failed(format!("page {page}: {why}"))
                }
                Polled::Done(found) if found.returned > PAGE_ITEMS => {
                    steam.release(query);
                    State::Failed(format!(
                        "page {page}: Steam counted {} results on a page of {PAGE_ITEMS}",
                        found.returned
                    ))
                }
                Polled::Done(found) => {
                    let returned = found.returned;
                    self.total = found.total;
                    for index in 0..returned {
                        match steam.item(query, index) {
                            Some(item) => self.items.push(item),
                            None => self.unread += 1,
                        }
                    }
                    steam.release(query);
                    let seen = u64::from(page - 1) * u64::from(PAGE_ITEMS) + u64::from(returned);
                    let more = returned > 0 && seen < u64::from(found.total);
                    if more && page < MAX_PAGES {
                        send(steam, account, page + 1, now_ms)
                    } else {
                        State::Done
                    }
                }
            };
        }
        self.progress()
    }

    pub fn progress(&self) -> Progress<'_> {
        match &self.state {
            State::Waiting { .. } => Progress::Waiting,
            State::Done => Progress::Done {
                items: &self.items,
                unread: self.unread,
                total: self.total,
            },
            State::Failed(why) => Progress::Failed(why),
        }
    }
}

fn send(steam: &mut impl Steam, account: u32, page: u32, now_ms: u64) -> State {
    let Some(query) = steam.subscribed_query(account, page) else {
        return State::Failed(format!("page {page}: Steam refused the query"));
    };
    match steam.send(query) {
        Some(call) => State::Waiting {
            account,
            page,
            query,
            call,
            since_ms: now_ms,
        },
        None => {
            steam.release(query);
            State::Failed(format!("page {page}: Steam did not send the query"))
        }
    }
}

#[cfg(test)]
mod tests;
