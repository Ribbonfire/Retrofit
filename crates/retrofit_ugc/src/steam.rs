//! The subset of Steamworks' `ISteamUGC`, `ISteamFriends` and `ISteamUtils` (SDK 1.53) that the panel uses. The
//! game's DLL implements it over the flat API, the tests with a fake.

use crate::item::Item;

/// A Steam API call in flight (`SteamAPICall_t`); Steam never gives 0 for one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Call(pub u64);

/// A UGC query (`UGCQueryHandle_t`); Steam never gives `u64::MAX` for one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Query(pub u64);

/// Where a call result stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Polled<T> {
    Pending,
    Done(T),
    /// The call failed, or Steam answered with a result other than OK. The string is for the log.
    Failed(String),
}

impl<T> Polled<T> {
    /// Maps the answer with `turn`, if there is one.
    pub fn map<U>(self, turn: impl FnOnce(T) -> U) -> Polled<U> {
        match self {
            Self::Pending => Polled::Pending,
            Self::Done(answer) => Polled::Done(turn(answer)),
            Self::Failed(why) => Polled::Failed(why),
        }
    }
}

/// A page of a query's results, as Steam counted them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    /// The results on this page, at most [`crate::listing::PAGE_ITEMS`].
    pub returned: u32,
    /// The results of the whole query.
    pub total: u32,
}

/// The player's vote on an item.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Vote {
    pub up: bool,
    pub down: bool,
}

/// The kind of call whose answer is only an `EResult`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    SetVote,
    Unsubscribe,
}

pub trait Steam {
    /// The player's account id (the Steam ID's low 32 bits); `None` while the game has not started Steam.
    fn account(&mut self) -> Option<u32>;
    /// A query for page `page` (from 1) of the items `account` is subscribed to in this game, newest subscription
    /// first, with whole descriptions; `None` when Steam refuses it.
    fn subscribed_query(&mut self, account: u32, page: u32) -> Option<Query>;
    /// Sends `query`; `None` when Steam refuses it.
    fn send(&mut self, query: Query) -> Option<Call>;
    fn poll_page(&mut self, call: Call) -> Polled<Page>;
    /// The `index`th result of a query whose page has arrived; `None` when Steam has no readable result there.
    fn item(&mut self, query: Query, index: u32) -> Option<Item>;
    /// Frees `query`; it is never used again.
    fn release(&mut self, query: Query);
    /// The number of items the player is subscribed to in this game, as the Steam client counts them
    /// (`GetNumSubscribedItems`); `None` while the game has not started Steam.
    fn subscribed_count(&mut self) -> Option<u32>;
    /// Asks Steam for `user`'s name: `true` while Steam is fetching it, `false` once it has it.
    fn request_name(&mut self, user: u64) -> bool;
    /// `user`'s name as Steam has it now; empty or a placeholder until it has been fetched.
    fn name(&mut self, user: u64) -> String;
    fn get_vote(&mut self, item: u64) -> Option<Call>;
    fn poll_vote(&mut self, call: Call) -> Polled<Vote>;
    fn set_vote(&mut self, item: u64, up: bool) -> Option<Call>;
    fn unsubscribe(&mut self, item: u64) -> Option<Call>;
    fn poll_outcome(&mut self, call: Call, outcome: Outcome) -> Polled<()>;
    /// Whether the Steam overlay is enabled for the game. Also `false` while the overlay is still loading.
    fn overlay_enabled(&mut self) -> bool;
    /// Opens `url` in the Steam overlay.
    fn open_page(&mut self, url: &str);
}

/// An item's page on the Steam Workshop.
pub fn item_url(item: u64) -> String {
    format!("https://steamcommunity.com/sharedfiles/filedetails/?id={item}")
}

/// Opens `item`'s Workshop page in the overlay, or returns why it cannot.
pub fn open_in_workshop(steam: &mut impl Steam, item: u64) -> Result<(), String> {
    if !steam.overlay_enabled() {
        return Err("the Steam overlay is off".to_owned());
    }
    steam.open_page(&item_url(item));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::Fake;

    #[test]
    fn an_item_opens_in_the_overlay_only_when_the_overlay_is_on() {
        let mut steam = Fake::default();
        assert_eq!(
            open_in_workshop(&mut steam, 42),
            Err("the Steam overlay is off".to_owned())
        );
        assert!(steam.opened.is_empty());
        steam.overlay = true;
        assert_eq!(open_in_workshop(&mut steam, 3_848_801_747), Ok(()));
        assert_eq!(
            steam.opened,
            ["https://steamcommunity.com/sharedfiles/filedetails/?id=3848801747"]
        );
    }
}
