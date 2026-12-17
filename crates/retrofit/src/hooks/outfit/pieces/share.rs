//! Looks of more than five skins, as other players see them. On the game's network a character names five skin items
//! and marks that there are more (`wire`). A Retrofit that sees such a player asks that player's Retrofit for the rest
//! through Steam (`steam::messages`), and answers the same question about its own player. So only players who wear or
//! see such a look send anything, and only to each other. With the skins shown plain nobody is asked, but questions
//! are still answered.
//!
//! An answer is accepted only from a player in this world, only about that player, and only while it packs into the
//! exact block that player's character arrived with. So it can name nothing the player could not have named with fewer
//! skins on, and a stale answer is never put on a new look. A flood from one player holds up nobody else: each look
//! drains what has arrived, and only each player's last answer counts.

use std::collections::{BTreeMap, BTreeSet};
use std::mem;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use retrofit_skins::limits;

use super::slots::SLOTS;
use super::switch::{self, Skins};
use super::table::{Table, Tag, Templates};
use super::wire::{self, Look, Named};
use super::{outfit, own_look, redress, seen};
use crate::log;
use crate::steam::messages::{Channel, Messages, Received};

const LOOK_EVERY: Duration = Duration::from_secs(1);
/// An unanswered question is asked again after this, and after `SOON_ASKED` tries, every `ASK_RARELY`.
const ASK_AGAIN: Duration = Duration::from_secs(5);
const ASK_RARELY: Duration = Duration::from_secs(60);
const SOON_ASKED: u32 = 12;
/// A player is answered no more often than this.
const ANSWER_AGAIN: Duration = Duration::from_secs(2);
/// How many batches one look takes from Steam at most.
const MOST_RECEIVED: usize = 64;
/// The most log lines this module writes in a session.
const MOST_LINES: usize = 200;

/// The first bytes of each kind of message.
const ASK: [u8; 4] = *b"RFA1";
const ANSWER: [u8; 4] = *b"RFL1";
/// Per slot: the Workshop item (u64, little-endian) and the place in it; item 0 for an empty slot.
const SLOT_BYTES: usize = 9;
const ANSWER_BYTES: usize = ANSWER.len() + SLOTS * SLOT_BYTES;
/// The item that stands for the Santa outfit; the place byte is then the outfit's own tag number.
const OUTFIT: u64 = u64::MAX;

static SHARE: Mutex<Share> = Mutex::new(Share::new());

/// The Steam messaging a look uses.
trait Post {
    fn accept(&mut self, player: u64);
    fn close(&mut self, player: u64);
    fn send(&mut self, player: u64, message: &[u8]) -> bool;
    /// Empty once everything that arrived has been taken.
    fn receive(&mut self) -> Vec<Received>;
}

struct GamePost(Messages);

impl Post for GamePost {
    fn accept(&mut self, player: u64) {
        self.0.accept(player);
    }

    fn close(&mut self, player: u64) {
        self.0.close(player);
    }

    fn send(&mut self, player: u64, message: &[u8]) -> bool {
        self.0.send(player, message)
    }

    fn receive(&mut self) -> Vec<Received> {
        // One byte more than our longest message, so a longer one is still told apart after the cut.
        self.0.receive(ANSWER_BYTES + 1)
    }
}

struct Share {
    looked: Option<Instant>,
    /// What each player of the world has answered, by Steam ID.
    looks: BTreeMap<u64, Look>,
    asked: BTreeMap<u64, Asked>,
    answered: BTreeMap<u64, Instant>,
    /// The players Steam takes messages from.
    open: BTreeSet<u64>,
    /// Lines written to the log so far.
    lines: usize,
}

struct Asked {
    look: Look,
    times: u32,
    last: Instant,
}

impl Share {
    const fn new() -> Self {
        Self {
            looked: None,
            looks: BTreeMap::new(),
            asked: BTreeMap::new(),
            answered: BTreeMap::new(),
            open: BTreeSet::new(),
            lines: 0,
        }
    }

    // `others` maps the world's other players to what each names; `own` is what this player's character names; `ask`
    // says whether the others' looks are wanted. Returns lines for the log.
    fn look(
        &mut self,
        others: &BTreeMap<u64, Look>,
        own: Option<&Look>,
        ask: bool,
        post: &mut impl Post,
        now: Instant,
    ) -> Vec<String> {
        self.looks.retain(|player, _| others.contains_key(player));
        self.asked.retain(|player, _| others.contains_key(player));
        (self.answered).retain(|_, last| now.duration_since(*last) < ANSWER_AGAIN);
        let own = own.filter(|own| wire::overflows(own));
        let needed = own.is_some() || (ask && !self.unknown(others).is_empty());
        let (open, unneeded): (BTreeSet<u64>, BTreeSet<u64>) = mem::take(&mut self.open)
            .into_iter()
            .partition(|player| needed && others.contains_key(player));
        self.open = open;
        for player in unneeded {
            post.close(player);
        }
        let mut lines = Vec::new();
        if !needed || others.is_empty() {
            return lines;
        }
        if own.is_some() {
            for &player in others.keys() {
                post.accept(player);
                self.open.insert(player);
            }
        }
        let (asks, answers) = received(post);
        for player in asks {
            let Some(own) = own else { break };
            if !others.contains_key(&player) || self.answered.contains_key(&player) {
                continue;
            }
            self.answered.insert(player, now);
            if post.send(player, &answer(own)) {
                lines.push(format!("skins: player {player} was told all of this one's"));
            }
        }
        for (player, look) in self.unknown(others) {
            if let Some(&told) = answers.get(&player)
                && !wire::has_more(&wire::completed(&look, &[told]))
            {
                self.looks.insert(player, told);
                lines.push(format!("skins: player {player} told all of theirs"));
            }
        }
        if ask {
            for (player, look) in self.unknown(others) {
                lines.extend(self.ask(player, look, post, now));
            }
        }
        lines.truncate(MOST_LINES - self.lines);
        self.lines += lines.len();
        lines
    }

    // The players whose look names more than is known.
    fn unknown(&self, others: &BTreeMap<u64, Look>) -> Vec<(u64, Look)> {
        let mut unknown = Vec::new();
        for (&player, &look) in others {
            let known = self.looks.get(&player).copied();
            if wire::has_more(&wire::completed(&look, known.as_slice())) {
                unknown.push((player, look));
            }
        }
        unknown
    }

    // Asks `player` for the whole of `look` once the backoff allows; returns a log line the first time.
    fn ask(
        &mut self,
        player: u64,
        look: Look,
        post: &mut impl Post,
        now: Instant,
    ) -> Option<String> {
        let mut times = 0;
        if let Some(asked) = self.asked.get(&player).filter(|asked| asked.look == look) {
            times = asked.times;
            let wait = if times < SOON_ASKED {
                ASK_AGAIN
            } else {
                ASK_RARELY
            };
            if now.duration_since(asked.last) < wait {
                return None;
            }
        }
        let asked = Asked {
            look,
            times: times + 1,
            last: now,
        };
        self.asked.insert(player, asked);
        self.open.insert(player);
        let how = if post.send(player, &ASK) {
            "asked"
        } else {
            "not asked, Steam refused"
        };
        (times == 0).then(|| format!("skins: player {player} wears more than five skins, {how}"))
    }
}

// Drains what has arrived: the players who asked, and the last answer of each player who answered.
fn received(post: &mut impl Post) -> (BTreeSet<u64>, BTreeMap<u64, Look>) {
    let (mut asks, mut answers) = (BTreeSet::new(), BTreeMap::new());
    for _ in 0..MOST_RECEIVED {
        let messages = post.receive();
        if messages.is_empty() {
            break;
        }
        for (player, message) in messages {
            if message == ASK {
                asks.insert(player);
            } else if let Some(look) = parse(&message) {
                answers.insert(player, look);
            }
        }
    }
    (asks, answers)
}

fn share() -> MutexGuard<'static, Share> {
    SHARE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the player `steam_id` is known to wear, whether it is this player or another.
pub(super) fn known(steam_id: u64) -> Option<Look> {
    if seen::account().is_some_and(|account| !seen::is_another(steam_id, account)) {
        return own_look::get();
    }
    share().looks.get(&steam_id).copied()
}

/// Whether a player the tick dresses could have a look to complete.
pub(super) fn watching() -> bool {
    own_look::get().is_some_and(|own| wire::overflows(&own)) || !share().looks.is_empty()
}

/// Runs on the player tick, about once a second: sends questions and answers, and has the players whose look is now
/// complete dressed again.
///
/// # Safety
/// `manager` is the game's PlayerManager, on the thread of its tick.
pub(super) unsafe fn tick(manager: *mut u8, table: &Table, templates: &Templates) {
    static POST: Mutex<Option<GamePost>> = Mutex::new(None);
    let now = Instant::now();
    let Some(account) = seen::account() else {
        return;
    };
    {
        let mut share = share();
        if (share.looked).is_some_and(|looked| now.duration_since(looked) < LOOK_EVERY) {
            return;
        }
        share.looked = Some(now);
    }
    let mut looks = BTreeMap::new();
    // SAFETY: the caller's contract.
    for player in unsafe { redress::players(manager) } {
        // SAFETY: a live player of the list, read between ticks.
        let (steam_id, look) = unsafe { redress::worn(player) };
        looks.insert(steam_id, wire::full_look(table, templates, &look));
    }
    let (others, own): (BTreeMap<u64, Look>, BTreeMap<u64, Look>) = (looks.iter())
        .map(|(&steam_id, &look)| (steam_id, look))
        .partition(|&(steam_id, _)| seen::is_another(steam_id, account));
    // The live character comes first, so a host's new pick reaches the others before the character is sent or saved.
    let own = (own.into_values())
        .find(wire::overflows)
        .or_else(own_look::get);
    let ask = switch::skins() == Skins::Shown;
    let mut post = POST.lock().unwrap_or_else(PoisonError::into_inner);
    if post.is_none() {
        *post = Messages::find(Channel::Skins).ok().map(GamePost);
    }
    if let Some(post) = post.as_mut() {
        let lines = share().look(&others, own.as_ref(), ask, post, now);
        for line in lines {
            log::line(&line);
        }
    }
    let completes = |(&steam_id, look): (&u64, &Look)| {
        wire::has_more(look) && !wire::has_more(&wire::completed(look, known(steam_id).as_slice()))
    };
    if looks.iter().any(completes) {
        redress::request_players();
    }
}

fn answer(look: &Look) -> Vec<u8> {
    let mut message = ANSWER.to_vec();
    for named in look {
        let (item, place) = match *named {
            Some(Named::Piece(Tag::Skin { item, place })) => (item, place),
            // The outfit's few numbers fit in a byte.
            Some(Named::Piece(Tag::Outfit(number))) => (OUTFIT, number.to_le_bytes()[0]),
            Some(Named::More) | None => (0, 0),
        };
        message.extend(item.to_le_bytes());
        message.push(place);
    }
    message
}

fn parse(message: &[u8]) -> Option<Look> {
    let slots = message.strip_prefix(&ANSWER)?;
    if message.len() != ANSWER_BYTES {
        return None;
    }
    let mut look = [None; SLOTS];
    let slots = slots.as_chunks::<SLOT_BYTES>().0;
    for (slot, (named, bytes)) in look.iter_mut().zip(slots).enumerate() {
        let [item @ .., place] = *bytes;
        let item = u64::from_le_bytes(item);
        *named = match item {
            0 => None,
            // No skin has a piece for the Face, or that many pieces.
            _ if slot == 0 || usize::from(place) >= limits::PIECES => return None,
            OUTFIT => Some(Named::Piece(Tag::Outfit(outfit::tag(place)?))),
            item => Some(Named::Piece(Tag::Skin { item, place })),
        };
    }
    Some(look)
}

#[cfg(test)]
mod tests;
