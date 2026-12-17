//! Check mode: the detour collects a call's leaf pairs first, before any leaf callback runs; then the game's traversal
//! runs with its leaf call retargeted to the recorder, which notes each pair before calling the game's leaf callback;
//! then the two lists are compared. The game's calls are the ones that count.
//!
//! A leaf callback may itself reach the traversal (a compound inside a compound). That nested call keeps its own
//! record: the outer call's record is set aside while the game's traversal runs, and restored afterwards.

use std::cell::RefCell;
use std::mem;

use super::traverse::LeafPair;
use super::{Call, Collected, Game, Lever, Scratch};
use crate::game::bullet::dbvt::DbvtNode;

thread_local! {
    // The game's leaf calls for the traversal call being checked on this thread, if any.
    static RECORD: RefCell<Option<Vec<LeafPair>>> = const { RefCell::new(None) };
}

/// Notes one leaf call, for the call being checked on this thread.
pub(super) fn note(a: *const DbvtNode, b: *const DbvtNode) {
    RECORD.with_borrow_mut(|record| {
        if let Some(record) = record {
            record.push((a, b));
        }
    });
}

/// # Safety
/// As for `Lever::run`, in check mode.
pub(super) unsafe fn run(lever: &Lever<'_>, call: &Call, scratch: &mut Scratch) {
    // SAFETY: the caller's contract.
    let collected = unsafe { lever.collect(call, scratch) };
    let mut record = mem::take(&mut scratch.record);
    record.clear();
    // SAFETY: the caller's contract.
    let record = unsafe { by_game_recorded(call, lever.game, Some(record)) }.unwrap_or_default();
    if let Collected::Pairs = collected {
        let counters = lever.counters;
        counters.traversed.bump();
        counters.leaf_calls.add(record.len() as u64);
        let counter = if scratch.pairs == record {
            &counters.equal
        } else {
            &counters.differ
        };
        counter.bump();
    }
    scratch.record = record;
}

/// The game's traversal on `call` with nothing recorded, kept apart from any outer call's record.
///
/// # Safety
/// As for `run`.
pub(super) unsafe fn by_game_unrecorded(call: &Call, game: &Game) {
    // SAFETY: the caller's contract.
    unsafe { by_game_recorded(call, game, None) };
}

// The game's traversal on `call`, with its leaf calls noted in `record` if there is one; returns `record`.
//
// # Safety
// As for `run`.
unsafe fn by_game_recorded(
    call: &Call,
    game: &Game,
    record: Option<Vec<LeafPair>>,
) -> Option<Vec<LeafPair>> {
    let outer = RECORD.replace(record);
    // SAFETY: the caller's contract.
    unsafe { call.by_game(game) };
    RECORD.replace(outer)
}
