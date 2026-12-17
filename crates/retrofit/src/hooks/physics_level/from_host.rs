//! Shares the host's Keep Advanced setting with the players who joined it.
//!
//! The host's Retrofit sends the setting to the others over Steam (`steam::messages`, on a channel of its own), and a
//! client's Gameplay page shows it on a closed row (`option_rows::host_set`). Only the host sends, since only its game
//! has the server object. A client accepts the message from any player in its world, because no other Retrofit sends
//! it, and forgets it after `SILENT` without a new one or once the sender has left the world (the host left, runs
//! no Retrofit, or has its Outfit part off).
//!
//! The player list comes from the PlayerManager's tick, which the Outfit part hooks for dressing
//! (`outfit::pieces::redress`), so both sides need that part on. The skins' messaging closes only its own channel
//! with a player, and a client accepts the players again at every look. The host still repeats the setting every
//! `TELL_EVERY` in case Steam dropped a message.

use std::collections::BTreeSet;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use crate::log;
use crate::steam::messages::{Channel, Messages, Received};

const LOOK_EVERY: Duration = Duration::from_secs(1);
/// How often the host repeats the setting, in case Steam dropped a message.
const TELL_EVERY: Duration = Duration::from_secs(5);
const SILENT: Duration = Duration::from_secs(20);
/// The message: these four bytes, then 1 for on and 0 for off.
const KEEP: [u8; 4] = *b"RFK1";
const MESSAGE_BYTES: usize = KEEP.len() + 1;
/// How many times one look polls Steam for received messages.
const MOST_RECEIVED: usize = 16;

const UNKNOWN: u8 = 0;
const OFF: u8 = 1;
const ON: u8 = 2;

/// What the client last heard, read by the options page's thread.
static HOST_KEEPS: AtomicU8 = AtomicU8::new(UNKNOWN);
/// Where the game keeps its server object's pointer.
static SERVER: OnceLock<usize> = OnceLock::new();
static FROM_HOST: Mutex<FromHost> = Mutex::new(FromHost::new());
static POST: Mutex<Option<Messages>> = Mutex::new(None);

/// The host's setting as this client last heard it. `None` on the host itself, or when no message has arrived.
pub(crate) fn host_keeps() -> Option<bool> {
    match HOST_KEEPS.load(Ordering::Relaxed) {
        ON => Some(true),
        OFF => Some(false),
        _ => None,
    }
}

/// Enables the ticks. `server` is where the game keeps its server object's pointer (`ClientPageSites::server_rva`).
pub(crate) fn open(server: usize) {
    let _ = SERVER.set(server);
}

/// Looks at the world's other players, at most once per `LOOK_EVERY`. `others` returns their Steam IDs.
///
/// # Safety
/// Must run on the PlayerManager's tick thread, the main thread, which is the one that sets the server pointer.
pub(crate) unsafe fn tick(others: impl FnOnce() -> Vec<u64>) {
    let Some(&server) = SERVER.get() else {
        return;
    };
    let now = Instant::now();
    let mut from_host = FROM_HOST.lock().unwrap_or_else(PoisonError::into_inner);
    if (from_host.looked).is_some_and(|looked| now.duration_since(looked) < LOOK_EVERY) {
        return;
    }
    from_host.looked = Some(now);
    // SAFETY: the pointer lives in the game's image, which stays mapped, and is read on the thread that writes it (the
    // caller's contract).
    let hosting = !unsafe { (server as *const *const c_void).read_volatile() }.is_null();
    let others: BTreeSet<u64> = others().into_iter().collect();
    let mut post = POST.lock().unwrap_or_else(PoisonError::into_inner);
    if post.is_none() {
        *post = Messages::find(Channel::HostSettings).ok();
    }
    let Some(post) = post.as_mut() else {
        return;
    };
    let hosting = hosting.then(super::is_kept);
    let (heard, line) = from_host.look(&others, hosting, post, now);
    HOST_KEEPS.store(
        match heard {
            Some(true) => ON,
            Some(false) => OFF,
            None => UNKNOWN,
        },
        Ordering::Relaxed,
    );
    if let Some(line) = line {
        log::line(&line);
    }
}

/// The Steam calls a look makes; a trait so tests can stand in for Steam.
trait Post {
    fn accept(&mut self, player: u64);
    fn send(&mut self, player: u64, message: &[u8]) -> bool;
    /// Returns an empty list once everything received has been taken.
    fn receive(&mut self) -> Vec<Received>;
}

impl Post for Messages {
    fn accept(&mut self, player: u64) {
        Messages::accept(self, player);
    }

    fn send(&mut self, player: u64, message: &[u8]) -> bool {
        Messages::send(self, player, message)
    }

    fn receive(&mut self) -> Vec<Received> {
        // One byte more than the message, so a longer one is not mistaken for it.
        Messages::receive(self, MESSAGE_BYTES + 1)
    }
}

struct FromHost {
    looked: Option<Instant>,
    /// What the host last sent to everyone, and when.
    told: Option<(bool, Instant)>,
    /// The players the host has told since its setting last changed.
    told_to: BTreeSet<u64>,
    /// What the client last heard, from whom, and when.
    heard: Option<(u64, bool, Instant)>,
}

impl FromHost {
    const fn new() -> Self {
        Self {
            looked: None,
            told: None,
            told_to: BTreeSet::new(),
            heard: None,
        }
    }

    // `hosting` is the host's own setting, or `None` on a client. Returns what the client has heard, plus a log line
    // when the host tells someone something new or the client hears a change.
    fn look(
        &mut self,
        others: &BTreeSet<u64>,
        hosting: Option<bool>,
        post: &mut impl Post,
        now: Instant,
    ) -> (Option<bool>, Option<String>) {
        match hosting {
            Some(kept) => {
                self.heard = None;
                (None, self.tell(others, kept, post, now))
            }
            None => {
                self.told = None;
                self.told_to.clear();
                self.hear(others, post, now)
            }
        }
    }

    fn tell(
        &mut self,
        others: &BTreeSet<u64>,
        kept: bool,
        post: &mut impl Post,
        now: Instant,
    ) -> Option<String> {
        if self.told.is_some_and(|(told, _)| told != kept) {
            self.told = None;
            self.told_to.clear();
        }
        let due = self
            .told
            .is_none_or(|(_, at)| now.duration_since(at) >= TELL_EVERY);
        let fresh: Vec<u64> = others.difference(&self.told_to).copied().collect();
        let to: Vec<u64> = if due {
            others.iter().copied().collect()
        } else {
            fresh.clone()
        };
        self.told_to.retain(|player| others.contains(player));
        let message = message(kept);
        for &player in &to {
            if post.send(player, &message) {
                self.told_to.insert(player);
            }
        }
        if due {
            self.told = Some((kept, now));
        }
        let told_fresh = fresh
            .iter()
            .filter(|player| self.told_to.contains(player))
            .count();
        (told_fresh > 0).then(|| {
            format!(
                "keep advanced: {told_fresh} joined player(s) told it is {}",
                if kept { "on" } else { "off" }
            )
        })
    }

    fn hear(
        &mut self,
        others: &BTreeSet<u64>,
        post: &mut impl Post,
        now: Instant,
    ) -> (Option<bool>, Option<String>) {
        for &player in others {
            post.accept(player);
        }
        let before = self.heard.map(|(_, kept, _)| kept);
        for _ in 0..MOST_RECEIVED {
            let received = post.receive();
            if received.is_empty() {
                break;
            }
            for (player, message) in received {
                if let Some(kept) = parse(&message).filter(|_| others.contains(&player)) {
                    self.heard = Some((player, kept, now));
                }
            }
        }
        if (self.heard).is_some_and(|(from, _, at)| {
            !others.contains(&from) || now.duration_since(at) >= SILENT
        }) {
            self.heard = None;
        }
        let heard = self.heard.map(|(_, kept, _)| kept);
        let line = (heard != before).then(|| match heard {
            Some(kept) => format!(
                "keep advanced: the host has it {}",
                if kept { "on" } else { "off" }
            ),
            None => "keep advanced: no word from the host".to_owned(),
        });
        (heard, line)
    }
}

fn message(kept: bool) -> [u8; MESSAGE_BYTES] {
    let [a, b, c, d] = KEEP;
    [a, b, c, d, u8::from(kept)]
}

fn parse(message: &[u8]) -> Option<bool> {
    match message.strip_prefix(&KEEP)? {
        [0] => Some(false),
        [1] => Some(true),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
