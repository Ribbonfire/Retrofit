//! Check mode: the game's walk runs with its leaf call retargeted to the recorder. Its leaf calls, less those of the
//! kept parts, must be the planned ones in the planned order, and every kept part must have as many points after the
//! walk as before it.
//!
//! A leaf call can itself start a walk, for a compound inside the compound. The outer walk's record is set aside
//! meanwhile.

use std::cell::RefCell;

use super::{Game, Scratch, Walk, holds_point};
use crate::game::bullet::convex::{self, ConvexAlgorithm};
use crate::game::bullet::islands;

thread_local! {
    // The children reached so far by the walk being checked on this thread, if there is one.
    static RECORD: RefCell<Option<Vec<i32>>> = const { RefCell::new(None) };
}

/// Records one leaf call of the walk being checked on this thread.
pub(super) fn note(child: i32) {
    RECORD.with_borrow_mut(|record| {
        if let Some(record) = record {
            record.push(child);
        }
    });
}

/// Runs the game's walk and returns whether it matched the plan in `scratch`.
///
/// # Safety
/// As for `run`, with `scratch` planned for this walk.
pub(super) unsafe fn same_as_game(walk: &Walk, game: &Game, scratch: &Scratch) -> bool {
    // SAFETY: the game's live pairs, read before the walk can add to them.
    let held: Vec<(*const ConvexAlgorithm, i32)> = unsafe {
        islands::elements(&raw const (*(*walk.callback).pairs).pairs)
            .iter()
            .filter(|pair| holds_point(pair.algorithm, game.convex_vtable))
            .map(|pair| (pair.algorithm, convex::own_points(pair.algorithm)))
            .collect()
    };
    let outer = RECORD.replace(Some(Vec::new()));
    // SAFETY: the caller's contract.
    unsafe { walk.by_game(game) };
    let record = RECORD.replace(outer).unwrap_or_default();
    let by_game = record
        .iter()
        .copied()
        .filter(|&child| usize::try_from(child).map_or(true, |child| !scratch.kept.has(child)));
    // SAFETY: the walk removes no pair, so each algorithm is still live.
    let points_now = |algorithm| unsafe { convex::own_points(algorithm) };
    by_game.eq(scratch.reached.iter().map(|reached| reached.child))
        && held
            .iter()
            .all(|&(algorithm, points)| points_now(algorithm) == points)
}

/// Runs the game's walk without adding to the record of an outer walk.
///
/// # Safety
/// As for `run`.
pub(super) unsafe fn unrecorded(walk: &Walk, game: &Game) {
    let outer = RECORD.replace(None);
    // SAFETY: the caller's contract.
    unsafe { walk.by_game(game) };
    RECORD.replace(outer);
}
