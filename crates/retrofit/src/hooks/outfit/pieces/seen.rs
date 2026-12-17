//! Skins that other players wear and this player is not subscribed to (`seen_skins`). About once a second the
//! PlayerManager's tick reads the tags on the other players' characters. A Workshop item they name that the table does
//! not hold goes to a worker thread, one at a time: Steam downloads it (`fetch`), and it passes the same checks as the
//! player's own skins and stays under the same crash quarantine from then on. The next look writes its pieces into
//! spare records (`pool`), grows the table and has the players dressed again.
//!
//! What a player wears is that player's claim alone, so each player gets as many items as one can wear
//! (`PLAYER_ITEMS`) and a share of the bytes (`fetch`), and the player who has had the fewest goes first. No one player
//! can use up the others' downloads or hold up their skins.
//!
//! The player is not subscribed to the item and gets no menu tile for it. Nothing is looked for while the skins are
//! shown plain. When SM RTX draws the scene, a skin waits until SM RTX has its folder (`smrtx::finds`), which for a
//! folder new to the disk means the next world; the wait is logged.

mod fetch;
mod game_workshop;

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use retrofit_skins::files;
use retrofit_ugc::steam::Steam;

use self::fetch::{Failure, Spent, Workshop};
use self::game_workshop::GameWorkshop;
use super::skin_files::{self, Made};
use super::slots::Character;
use super::switch::{self, Skins};
use super::table::{self, Table};
use super::{DIRECTORIES, guard, hook, pool, redress, smrtx, wire};
use crate::steam::ugc::GameSteam;
use crate::{kill_switch, log};

const LOOK_EVERY: Duration = Duration::from_secs(1);
/// An item Steam failed on is tried again this much later, `MOST_TRIES` in all.
const TRY_AGAIN: Duration = Duration::from_secs(60);
const MOST_TRIES: u32 = 3;
/// The most items looked up in a game for one player (one per slot a skin fills), and for all players together.
const PLAYER_ITEMS: usize = 8;
const MOST_LOOKED_UP: usize = 64;
/// After this long without a tick that looks for skins, the worker stops.
const QUIET: Duration = Duration::from_secs(2);
/// The high half of every player's Steam ID: a public individual account on a desktop.
const INDIVIDUAL: u64 = 0x0110_0001;

/// Whether the skin of an item in a folder may be loaded, or why not.
pub type Allowed = dyn Fn(u64, &Path) -> Result<(), String> + Send + Sync;

/// What loading other players' skins needs from process start.
pub struct Others {
    /// Retrofit's folder, `DLLModules\Retrofit`.
    pub folder: PathBuf,
    /// Where Steam keeps a Workshop item of the game.
    pub item_folder: Box<dyn Fn(u64) -> Option<PathBuf> + Send + Sync>,
    /// The crash quarantine.
    pub allowed: Box<Allowed>,
}

static OTHERS: OnceLock<Others> = OnceLock::new();
static SEEN: Mutex<Seen> = Mutex::new(Seen::new());
/// The last tick that looked for skins.
static TICKED: Mutex<Option<Instant>> = Mutex::new(None);

/// Looks for other players' skins from now on.
pub fn look_for(others: Others) {
    // Called once, at process attach.
    let _ = OTHERS.set(others);
}

struct Seen {
    looked: Option<Instant>,
    busy: bool,
    tried: BTreeMap<u64, Tried>,
    /// How many items were looked up for each player, by Steam ID.
    players: BTreeMap<u64, usize>,
    /// Items that did not fit their player's share of the downloads: not fetched for that player again, but still for
    /// another.
    past_share: BTreeSet<Wanted>,
    /// Skins the worker has made that the table does not hold yet.
    ready: Vec<Made>,
    /// The items of `ready` already logged as waiting for SM RTX.
    said_waiting: BTreeSet<u64>,
}

/// An item a player wears.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Wanted {
    player: u64,
    item: u64,
}

struct Tried {
    times: u32,
    /// When it may be tried again; `None` for never.
    again: Option<Instant>,
}

impl Seen {
    const fn new() -> Self {
        Self {
            looked: None,
            busy: false,
            tried: BTreeMap::new(),
            players: BTreeMap::new(),
            past_share: BTreeSet::new(),
            ready: Vec::new(),
            said_waiting: BTreeSet::new(),
        }
    }

    // Whether a look is due; if so, this call counts as it.
    fn due(&mut self, now: Instant) -> bool {
        let due = (self.looked).is_none_or(|looked| now.duration_since(looked) >= LOOK_EVERY);
        if due {
            self.looked = Some(now);
        }
        due
    }

    // Picks the item of `wanted` whose player has had the fewest looked up, and marks the worker busy with it.
    fn next(&mut self, wanted: &[Wanted], now: Instant) -> Option<Wanted> {
        if self.busy {
            return None;
        }
        let &next = (wanted.iter())
            .filter(|wanted| self.open(wanted, now))
            .min_by_key(|wanted| self.looked_up_for(wanted.player))?;
        if !self.tried.contains_key(&next.item) {
            *self.players.entry(next.player).or_default() += 1;
        }
        self.busy = true;
        let tried = self.tried.entry(next.item).or_insert(Tried {
            times: 0,
            again: None,
        });
        tried.times += 1;
        tried.again = None;
        Some(next)
    }

    fn looked_up_for(&self, player: u64) -> usize {
        self.players.get(&player).copied().unwrap_or_default()
    }

    // Whether the worker may take it up now.
    fn open(&self, wanted: &Wanted, now: Instant) -> bool {
        if self.past_share.contains(wanted) {
            return false;
        }
        match self.tried.get(&wanted.item) {
            Some(tried) => tried.again.is_some_and(|again| now >= again),
            None => {
                self.looked_up_for(wanted.player) < PLAYER_ITEMS
                    && self.tried.len() < MOST_LOOKED_UP
            }
        }
    }

    // Takes back the last try of `item`, so it may be taken up again at once.
    fn untry(&mut self, item: u64, now: Instant) {
        if let Some(tried) = self.tried.get_mut(&item) {
            tried.times -= 1;
            tried.again = Some(now);
        }
    }

    // Records the outcome for `wanted` and returns the log line.
    fn finish(&mut self, wanted: Wanted, brought: Result<Made, Failure>, now: Instant) -> String {
        self.busy = false;
        let item = wanted.item;
        match brought {
            Ok(made) => {
                let line = format!(
                    "seen skins: item {item} is here for another player, {} piece(s)",
                    made.pieces.len()
                );
                self.ready.push(made);
                line
            }
            Err(Failure::ForGood(why)) => format!("seen skins: item {item} left out, {why}"),
            Err(Failure::PastShare(why)) => {
                self.past_share.insert(wanted);
                self.untry(item, now);
                format!("seen skins: item {item} left out for the player who wears it, {why}")
            }
            Err(Failure::Stopped) => {
                self.untry(item, now);
                format!("seen skins: item {item} waits until skins are looked for again")
            }
            Err(Failure::ForNow(why)) => {
                let tried = self.tried.get_mut(&item);
                if let Some(tried) = tried.filter(|tried| tried.times < MOST_TRIES) {
                    tried.again = Some(now + TRY_AGAIN);
                    format!("seen skins: item {item} did not come, {why}; it is tried again")
                } else {
                    format!("seen skins: item {item} left out, {why}")
                }
            }
        }
    }
}

fn seen() -> MutexGuard<'static, Seen> {
    SEEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs on the PlayerManager's tick: puts what the worker made into the table and hands the worker what other players
/// wear.
///
/// # Safety
/// `manager` is the game's PlayerManager, on the thread of its tick.
pub(super) unsafe fn tick(manager: *mut u8) {
    let Some(others) = OTHERS.get() else {
        return;
    };
    if switch::skins() == Skins::Plain || kill_switch::tripped() {
        return;
    }
    let (Some(pieces), Some(account)) = (table::get(), account()) else {
        return;
    };
    let now = Instant::now();
    *TICKED.lock().unwrap_or_else(PoisonError::into_inner) = Some(now);
    let ready: Vec<Made> = {
        let mut seen = seen();
        if !seen.due(now) {
            return;
        }
        let ready: Vec<Made> = (seen.ready)
            .extract_if(.., |made| smrtx::finds(&made.content))
            .collect();
        let waiting: Vec<u64> = (seen.ready.iter()).map(|made| made.item).collect();
        for item in waiting {
            if seen.said_waiting.insert(item) {
                log::line(&format!(
                    "seen skins: item {item} waits for SM RTX's next world, which is given its folder"
                ));
            }
        }
        ready
    };
    for made in ready {
        let item = made.item;
        // SAFETY: on the PlayerManager's tick thread, the only thread that grows the table.
        if let Err(why) = unsafe { join(made) } {
            log::line(&format!("seen skins: item {item} left out, {why}"));
        }
    }
    let mut wanted = Vec::new();
    // SAFETY: the caller's contract.
    for player in unsafe { redress::players(manager) } {
        // SAFETY: a live player of the list, read between ticks.
        let (steam_id, look) = unsafe { redress::worn(player) };
        if is_another(steam_id, account) {
            let items = missing(&pieces.table, &look).into_iter();
            wanted.extend(items.map(|item| Wanted {
                player: steam_id,
                item,
            }));
        }
    }
    let next = seen().next(&wanted, now);
    if let Some(next) = next {
        fetch(others, next);
    }
}

/// Whether skins are still looked for; the worker asks before each call to Steam.
fn looking() -> bool {
    let ticked = *TICKED.lock().unwrap_or_else(PoisonError::into_inner);
    ticked.is_some_and(|ticked| ticked.elapsed() < QUIET)
}

/// This player's account id, once the game has started Steam.
pub(super) fn account() -> Option<u32> {
    static STEAM: Mutex<Option<GameSteam>> = Mutex::new(None);
    static ACCOUNT: OnceLock<u32> = OnceLock::new();
    if let Some(&account) = ACCOUNT.get() {
        return Some(account);
    }
    let mut steam = STEAM.lock().unwrap_or_else(PoisonError::into_inner);
    if steam.is_none() {
        *steam = GameSteam::find().ok();
    }
    let account = steam.as_mut()?.account()?;
    Some(*ACCOUNT.get_or_init(|| account))
}

/// Whether `steam_id` is an individual player's account other than `account`.
pub(super) fn is_another(steam_id: u64, account: u32) -> bool {
    steam_id >> 32 == INDIVIDUAL && steam_id & u64::from(u32::MAX) != u64::from(account)
}

/// The items `look`'s tags name that `table` has no skin for.
fn missing(table: &Table, look: &Character) -> Vec<u64> {
    let mut items = wire::named_items(look);
    items.retain(|&item| !table.holds(item));
    items
}

/// Puts the pieces of `made` into the game and the table, and has the players dressed again.
///
/// # Safety
/// On the thread of the PlayerManager's tick.
unsafe fn join(mut made: Made) -> Result<(), String> {
    let directories = DIRECTORIES.load(Ordering::Acquire);
    let (Some(pieces), false) = (table::get(), directories.is_null()) else {
        return Err("the game's items are not in".to_owned());
    };
    if let Some(why) = pieces.table.refusal(&made.pieces) {
        return Err(why);
    }
    // SAFETY: the manager the folder setup registered with, which lives for the process and locks itself.
    if !unsafe { hook().register(directories, &made.content) } {
        return Err(format!("the game turned {} down", made.content.variable()));
    }
    guard::watch(made.guarded);
    // SAFETY: the manager the loader filled, whose lists no longer change.
    let bound = unsafe { pool::bind(pieces.lists.manager(), &mut made.pieces) }?;
    let mut grown = pieces.clone();
    grown.table.pieces.extend(made.pieces);
    grown.templates.extend(bound);
    table::publish(grown);
    redress::request();
    Ok(())
}

fn fetch(others: &'static Others, wanted: Wanted) {
    /// Held only by the single worker thread at work.
    static SPENT: Mutex<Spent> = Mutex::new(Spent::new());
    let work = move || {
        let brought = panic::catch_unwind(AssertUnwindSafe(|| {
            let mut workshop = GameWorkshop::find().map_err(Failure::ForNow)?;
            let mut spent = SPENT.lock().unwrap_or_else(PoisonError::into_inner);
            bring(others, &mut workshop, wanted, &mut spent)
        }));
        let brought = brought
            .unwrap_or_else(|_| Err(Failure::ForGood("Retrofit's code panicked".to_owned())));
        let brought = match brought {
            Err(Failure::ForNow(_)) if !looking() => Err(Failure::Stopped),
            brought => brought,
        };
        let line = seen().finish(wanted, brought, Instant::now());
        log::line(&line);
    };
    let spawned = thread::Builder::new()
        .name("retrofit seen skins".to_owned())
        .spawn(work);
    if let Err(error) = spawned {
        let failure = Failure::ForNow(format!("no thread ({error})"));
        let line = seen().finish(wanted, Err(failure), Instant::now());
        log::line(&line);
    }
}

/// Downloads `wanted`'s item from the Workshop and makes its skin ready for the table.
fn bring(
    others: &Others,
    workshop: &mut impl Workshop,
    wanted: Wanted,
    spent: &mut Spent,
) -> Result<Made, Failure> {
    let item = wanted.item;
    let folder = (others.item_folder)(item)
        .ok_or_else(|| Failure::ForGood("the game is not in a Steam library".to_owned()))?;
    (others.allowed)(item, &folder).map_err(Failure::ForGood)?;
    fetch::bring(workshop, wanted, &folder, spent)?;
    files::read_skin(item, &folder)
        .unwrap_or_else(|| Err("it is no skin".to_owned()))
        .and_then(|skin| skin_files::make(&skin, &others.folder, true))
        .map_err(Failure::ForGood)
}

#[cfg(test)]
mod tests;
