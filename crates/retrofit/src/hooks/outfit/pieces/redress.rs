//! Applies the community skins switch at once to players already dressed. The game redresses a live player in its
//! PlayerManager's tick: once Steam has checked a player's items, the tick writes the customization into the player and
//! steps its revision, and the player's visual, seeing the revision change, rebuilds the character and plays the
//! game's change effect.
//!
//! The world update's one call of the tick is retargeted. After the switch moves, each player's customization is read
//! again with the current choice before the game's tick runs, and written back with its revision stepped where that
//! changes what the game shows. The write is thus the game's own kind, on its thread, at its moment; nothing goes over
//! the network, and a player whose look the choice does not affect is left alone.
//!
//! A customization read before the switch moved can still reach a player after it: the tick writes one Steam has just
//! checked, read with the old choice. So once the switch has moved in this process, each tick ends by reading again,
//! the same way, the players the tick itself dressed. The same reads complete a look of more than five skins (`share`).

use std::mem;
use std::ptr;
use std::sync::OnceLock;
use std::sync::atomic::{self, AtomicBool, Ordering};

use super::slots::{self, Character};
use super::switch::{self, Skins};
use super::table::{self, Table, Templates};
use super::under::Catalogue;
use super::wire::{self, Look};
use super::{seen, share};
use crate::game::build::{PieceRedressSites, player, player_manager};
use crate::game::image::Image;
use crate::hooks::{InstallError, physics_level};
use crate::module::Pinned;
use crate::patch::call;
use crate::{kill_switch, log};

type TickFn = unsafe extern "C-unwind" fn(manager: *mut u8, ticks: i32);

/// More players than a world holds; the walk of a list that never returns to its head stops here.
const MOST_PLAYERS: usize = 256;

static TICK: OnceLock<TickFn> = OnceLock::new();
/// Raised by the switch, taken by the next tick.
static REQUESTED: AtomicBool = AtomicBool::new(false);
/// Whether the switch has moved in this process: from then on each tick's own dressing is read again.
static MOVED: AtomicBool = AtomicBool::new(false);
/// Raised by the switch, taken by the main menu's next frame (`character_menu`).
static MENU_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Redresses the players at a world's next tick and the main menu's character at its next frame, with the switch's
/// choice at that time.
pub fn request() {
    MOVED.store(true, Ordering::Relaxed);
    MENU_REQUESTED.store(true, Ordering::Release);
    request_players();
}

/// Rereads the players at a world's next tick.
pub(super) fn request_players() {
    REQUESTED.store(true, Ordering::Release);
}

/// Whether the main menu's character should be read again; the call takes the request.
pub fn take_menu_request() -> bool {
    MENU_REQUESTED.swap(false, Ordering::AcqRel)
}

/// Whether a redress was requested since the last call; the call takes the request.
#[cfg(test)]
pub fn take_request() -> bool {
    REQUESTED.swap(false, Ordering::AcqRel)
}

/// Whether the switch has moved in this process, so each tick's own dressing is read again.
#[cfg(test)]
pub fn watching() -> bool {
    MOVED.load(Ordering::Relaxed)
}

/// Retargets the world update's call of the PlayerManager's tick to the detour; `_pinned` keeps the detour loaded for
/// good.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs that call yet
/// (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &PieceRedressSites,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let (tick, call) = (address(sites.tick.rva)?, address(sites.tick_call.rva)?);
    // SAFETY: the address is the game function discovery matched against the reference body, of the type named.
    let original = unsafe { mem::transmute::<usize, TickFn>(tick) };
    TICK.set(original)
        .map_err(|_| InstallError::AlreadyInstalled)?;
    let detour: TickFn = tick_detour;
    // SAFETY: a verified call in the exe's code, which stays loaded; no thread runs it yet (the caller's contract); the
    // detour takes the tick's arguments and passes them on.
    unsafe { call::retarget(call as *mut u8, tick, detour as usize) }
        .map_err(InstallError::at("the PlayerManager's tick call"))
}

// # Safety
// Called from the world update's call site, with its arguments: the live PlayerManager and the ticks to run.
unsafe extern "C-unwind" fn tick_detour(manager: *mut u8, ticks: i32) {
    // The detour is reached only through the call retargeted after TICK was set.
    let tick = TICK.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the game's own call, passed through with its own arguments.
    let run_tick = || unsafe { tick(manager, ticks) };
    // First, because a skin it brings in redresses that skin's wearers.
    // SAFETY: the game's PlayerManager, on the thread of its tick.
    unsafe { seen::tick(manager) };
    let tripped = kill_switch::tripped();
    if !tripped {
        // SAFETY: as above, the main thread.
        unsafe { physics_level::from_host::tick(|| other_players(manager)) };
    }
    let pieces = table::get().filter(|_| !tripped);
    let Some(table::Pieces {
        table,
        templates,
        lists,
    }) = pieces
    else {
        run_tick();
        return;
    };
    // SAFETY: as above.
    unsafe { share::tick(manager, table, templates) };
    let pass = Pass {
        table,
        templates,
        shown: switch::skins(),
        known: share::known,
        requested: REQUESTED.swap(false, Ordering::AcqRel),
        watching: MOVED.load(Ordering::Relaxed) || share::watching(),
    };
    // SAFETY: the game's PlayerManager, on the thread of its tick, which walks and writes its players the same way.
    let dressed = unsafe { pass.around(manager, lists, run_tick) };
    if dressed > 0 {
        let how = match pass.shown {
            Skins::Shown => "wear their skins again",
            Skins::Plain => "wear the vanilla items under their skins",
        };
        log::line(&format!("community skins: {dressed} players {how}"));
    }
}

/// One tick's share of the switch's work: what it reads the players with, and what it must do.
struct Pass<'a> {
    table: &'a Table,
    templates: &'a Templates,
    shown: Skins,
    /// What a player is known to wear, by Steam ID.
    known: fn(u64) -> Option<Look>,
    /// Reread every player before the tick.
    requested: bool,
    /// Reread the players the tick dresses.
    watching: bool,
}

impl Pass<'_> {
    /// Runs `tick` with the reads the pass asks for around it, and returns how many players' looks they changed.
    ///
    /// # Safety
    /// `manager` points at a PlayerManager whose players' list is whole and changed only by `tick`: each node's first
    /// word is the next node, the head's is the first node, and each node's `NODE_PLAYER` is a live player or null.
    unsafe fn around(
        &self,
        manager: *mut u8,
        catalogue: &impl Catalogue,
        tick: impl FnOnce(),
    ) -> usize {
        let mut dressed = 0;
        if self.requested {
            // SAFETY: the caller's contract.
            let all = unsafe { players(manager) };
            for player in all {
                // SAFETY: a live player of the list, written between ticks, the way the tick writes it.
                dressed += usize::from(unsafe { self.redress_player(player, catalogue) });
            }
        }
        if !self.watching {
            tick();
            return dressed;
        }
        // SAFETY: the caller's contract.
        let listed = unsafe { players(manager) };
        let mut before = Vec::with_capacity(listed.len());
        for player in listed {
            // SAFETY: a live player of the list.
            before.push((player, unsafe { revision(player) }));
        }
        tick();
        // A player the tick did not step keeps the look read above; one it stepped or brought in may have been read
        // before the switch moved. Players are told apart by address alone, so one the tick dropped is never read.
        // SAFETY: the list as the tick left it, whole (the caller's contract).
        let after = unsafe { players(manager) };
        for player in after {
            // SAFETY: a live player of the list.
            let kept = before.contains(&(player, unsafe { revision(player) }));
            if !kept {
                // SAFETY: as above, written between ticks.
                dressed += usize::from(unsafe { self.redress_player(player, catalogue) });
            }
        }
        dressed
    }

    /// Rereads `player`'s customization as the pass says and writes it back. Returns whether that changes what the game
    /// shows, in which case the revision is stepped too.
    ///
    /// # Safety
    /// `player` is a live player, whose customization and revision nothing else writes meanwhile.
    unsafe fn redress_player(&self, player: *mut u8, catalogue: &impl Catalogue) -> bool {
        // SAFETY: the caller's contract; `Character` is bytes, read and written whole.
        unsafe {
            let (steam_id, before) = worn(player);
            let mut look = before;
            let known = (self.known)(steam_id);
            let changed = wire::reread(
                self.table,
                &mut look,
                self.templates,
                catalogue,
                self.shown,
                known.as_slice(),
            );
            if !changed {
                return false;
            }
            ptr::write_unaligned(player.add(player::CUSTOMIZATION).cast::<Character>(), look);
            if slots::looks_alike(&before, &look) {
                return false;
            }
            // The visual rebuilds once it sees the revision move: the look must be in before it does.
            atomic::compiler_fence(Ordering::Release);
            let revision = player.add(player::REVISION).cast::<i32>();
            ptr::write_unaligned(revision, ptr::read_unaligned(revision).wrapping_add(1));
        }
        true
    }
}

/// `manager`'s players, in the list's order, at most `MOST_PLAYERS`.
///
/// # Safety
/// `manager` points at a PlayerManager whose players' list is whole: each node's first word is the next node, and the
/// head's is the first node.
pub(super) unsafe fn players(manager: *mut u8) -> Vec<*mut u8> {
    // SAFETY: the caller's contract: the manager's list head.
    let head = unsafe { ptr::read(manager.add(player_manager::PLAYERS).cast::<*const u8>()) };
    let mut players = Vec::new();
    if head.is_null() {
        return players;
    }
    // SAFETY: the head is a node of the whole list (the caller's contract); its first word is the first node.
    let mut node = unsafe { next(head) };
    for _ in 0..MOST_PLAYERS {
        if node.is_null() || node == head {
            break;
        }
        // SAFETY: a node of the whole list, not its head.
        let player = unsafe { ptr::read(node.add(player_manager::NODE_PLAYER).cast::<*mut u8>()) };
        if !player.is_null() {
            players.push(player);
        }
        // SAFETY: as above.
        node = unsafe { next(node) };
    }
    players
}

// # Safety
// `node` is a node of a whole list.
unsafe fn next(node: *const u8) -> *const u8 {
    // SAFETY: the caller's contract; a node's first word is the next node.
    unsafe { ptr::read(node.cast::<*const u8>()) }
}

/// The Steam IDs of the players in `manager`'s world other than the local player.
///
/// # Safety
/// As for `players`, read on the thread of the tick.
unsafe fn other_players(manager: *mut u8) -> Vec<u64> {
    let Some(account) = seen::account() else {
        return Vec::new();
    };
    // SAFETY: the caller's contract.
    let players = unsafe { players(manager) };
    (players.into_iter())
        // SAFETY: a live player of the list.
        .map(|player| unsafe { ptr::read_unaligned(player.add(player::STEAM_ID).cast::<u64>()) })
        .filter(|&steam_id| seen::is_another(steam_id, account))
        .collect()
}

/// The Steam ID of `player` and the customization it wears.
///
/// # Safety
/// `player` is a live player, read on the thread of the tick, between ticks.
pub(super) unsafe fn worn(player: *const u8) -> (u64, Character) {
    // SAFETY: the caller's contract; `Character` is bytes, read whole.
    unsafe {
        (
            ptr::read_unaligned(player.add(player::STEAM_ID).cast::<u64>()),
            ptr::read_unaligned(player.add(player::CUSTOMIZATION).cast::<Character>()),
        )
    }
}

// # Safety
// `player` is a live player.
unsafe fn revision(player: *mut u8) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { ptr::read_unaligned(player.add(player::REVISION).cast::<i32>()) }
}

#[cfg(test)]
mod tests;
