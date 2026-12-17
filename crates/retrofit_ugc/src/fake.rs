//! A fake Steam for tests: subscribed items in a list, calls that answer after a set number of polls, and a record of
//! every query still open. Using a query after its release panics, since in the real API that reads freed memory.

use std::collections::HashMap;

use crate::item::Item;
use crate::listing::PAGE_ITEMS;
use crate::steam::{Call, Outcome, Page, Polled, Query, Steam, Vote};

#[derive(Default)]
pub struct Fake {
    pub account: Option<u32>,
    /// The subscribed items, newest subscription first.
    pub subscribed: Vec<Item>,
    /// How many polls each call stays pending.
    pub pending_polls: u32,
    pub refuse_query: bool,
    pub refuse_send: bool,
    /// Refuse vote reads, votes and unsubscribes outright.
    pub refuse_requests: bool,
    /// Pages (from 1) whose call fails.
    pub failing_pages: Vec<u32>,
    /// Pages (from 1) that drop their last result, as Steam might for an item it cannot return.
    pub short_pages: Vec<u32>,
    /// Pages (from 1) that report one result more than a page holds.
    pub overfull_pages: Vec<u32>,
    /// Results counted in the query's total that no longer exist, as when items are removed mid-query.
    pub phantom: u32,
    /// Items with no readable result.
    pub unreadable: Vec<u64>,
    /// The `GetNumSubscribedItems` answer.
    pub counted: Option<u32>,
    /// Users' names, and how many requests each takes before Steam has it.
    pub names: HashMap<u64, (String, u32)>,
    pub votes: HashMap<u64, Vote>,
    /// Items whose vote or unsubscribe call fails.
    pub failing_items: Vec<u64>,
    pub overlay: bool,
    pub opened: Vec<String>,
    /// Queries created and not yet released.
    pub open: Vec<Query>,
    /// Queries created in total.
    pub queries: u32,
    next: u64,
    pages: HashMap<Query, u32>,
    calls: HashMap<Call, Pending>,
    polls: HashMap<Call, u32>,
}

enum Pending {
    Page(Query),
    Vote(u64),
    Outcome(u64, Outcome),
}

impl Fake {
    pub fn with_items(count: u64) -> Self {
        Self {
            account: Some(7),
            subscribed: (1..=count).map(item).collect(),
            ..Self::default()
        }
    }

    fn next_id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn call(&mut self, pending: Pending) -> Call {
        let call = Call(self.next_id());
        self.calls.insert(call, pending);
        call
    }

    // Counts a poll of `call`; true once it has been polled more than `pending_polls` times.
    fn ready(&mut self, call: Call) -> bool {
        let polls = self.polls.entry(call).or_default();
        *polls += 1;
        *polls > self.pending_polls && self.calls.contains_key(&call)
    }

    fn page(&self, query: Query) -> u32 {
        assert!(
            self.open.contains(&query),
            "{query:?} was used after its release"
        );
        self.pages[&query]
    }
}

pub fn item(id: u64) -> Item {
    Item {
        id,
        title: format!("Item {id}"),
        description: String::new(),
        owner: 1000 + id,
        updated: 0,
        subscribed: 0,
        file_size: 0,
        votes_up: 0,
        votes_down: 0,
        score: 0.0,
        preview_url: None,
        subscriptions: None,
    }
}

impl Steam for Fake {
    fn account(&mut self) -> Option<u32> {
        self.account
    }

    fn subscribed_query(&mut self, account: u32, page: u32) -> Option<Query> {
        if self.refuse_query || Some(account) != self.account || page == 0 {
            return None;
        }
        let query = Query(self.next_id());
        self.queries += 1;
        self.open.push(query);
        self.pages.insert(query, page);
        Some(query)
    }

    fn send(&mut self, query: Query) -> Option<Call> {
        if self.refuse_send {
            return None;
        }
        let _ = self.page(query);
        Some(self.call(Pending::Page(query)))
    }

    fn poll_page(&mut self, call: Call) -> Polled<Page> {
        if !self.ready(call) {
            return Polled::Pending;
        }
        let Some(Pending::Page(query)) = self.calls.remove(&call) else {
            return Polled::Failed("not a page's call".to_owned());
        };
        let page = self.page(query);
        if self.failing_pages.contains(&page) {
            return Polled::Failed("Steam's result 2".to_owned());
        }
        let held = u32::try_from(self.subscribed.len()).expect("a test's count");
        let mut returned = held.saturating_sub((page - 1) * PAGE_ITEMS).min(PAGE_ITEMS);
        if self.short_pages.contains(&page) {
            returned = returned.saturating_sub(1);
        }
        if self.overfull_pages.contains(&page) {
            returned = PAGE_ITEMS + 1;
        }
        Polled::Done(Page {
            returned,
            total: held + self.phantom,
        })
    }

    fn item(&mut self, query: Query, index: u32) -> Option<Item> {
        let page = self.page(query);
        let at = usize::try_from((page - 1) * PAGE_ITEMS + index).expect("a test's index");
        let item = self.subscribed.get(at)?;
        (!self.unreadable.contains(&item.id)).then(|| item.clone())
    }

    fn release(&mut self, query: Query) {
        let _ = self.page(query);
        self.open.retain(|&open| open != query);
    }

    fn subscribed_count(&mut self) -> Option<u32> {
        self.counted
    }

    fn request_name(&mut self, user: u64) -> bool {
        match self.names.get_mut(&user) {
            Some((_, asks)) if *asks > 0 => {
                *asks -= 1;
                true
            }
            _ => false,
        }
    }

    fn name(&mut self, user: u64) -> String {
        match self.names.get(&user) {
            Some((name, 0)) => name.clone(),
            _ => String::new(),
        }
    }

    fn get_vote(&mut self, item: u64) -> Option<Call> {
        (!self.refuse_requests).then(|| self.call(Pending::Vote(item)))
    }

    fn poll_vote(&mut self, call: Call) -> Polled<Vote> {
        if !self.ready(call) {
            return Polled::Pending;
        }
        match self.calls.remove(&call) {
            Some(Pending::Vote(item)) if self.failing_items.contains(&item) => {
                Polled::Failed("Steam's result 2".to_owned())
            }
            Some(Pending::Vote(item)) => {
                Polled::Done(self.votes.get(&item).copied().unwrap_or_default())
            }
            _ => Polled::Failed("not a vote's call".to_owned()),
        }
    }

    fn set_vote(&mut self, item: u64, up: bool) -> Option<Call> {
        if self.refuse_requests {
            return None;
        }
        let call = self.call(Pending::Outcome(item, Outcome::SetVote));
        if !self.failing_items.contains(&item) {
            self.votes.insert(item, Vote { up, down: !up });
        }
        Some(call)
    }

    fn unsubscribe(&mut self, item: u64) -> Option<Call> {
        (!self.refuse_requests).then(|| self.call(Pending::Outcome(item, Outcome::Unsubscribe)))
    }

    fn poll_outcome(&mut self, call: Call, outcome: Outcome) -> Polled<()> {
        if !self.ready(call) {
            return Polled::Pending;
        }
        match self.calls.remove(&call) {
            Some(Pending::Outcome(item, made)) if made == outcome => {
                if self.failing_items.contains(&item) {
                    return Polled::Failed("Steam's result 2".to_owned());
                }
                if outcome == Outcome::Unsubscribe {
                    self.subscribed.retain(|subscribed| subscribed.id != item);
                }
                Polled::Done(())
            }
            _ => Polled::Failed("not that call".to_owned()),
        }
    }

    fn overlay_enabled(&mut self) -> bool {
        self.overlay
    }

    fn open_page(&mut self, url: &str) {
        self.opened.push(url.to_owned());
    }
}
