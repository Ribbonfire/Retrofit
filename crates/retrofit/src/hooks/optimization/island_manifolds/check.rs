//! Check mode: the detour files the call first; what it appended to each active island and left in each body is
//! recorded and undone; then the game's function files the call, and the two results are compared. The game's filing
//! is kept.
//!
//! Undoing needs only the islands' sizes and the bodies' two activation fields: the detour appends only to active
//! islands (getIsland returns no other) and changes a body only through activate. getIsland's lookup memo keeps what
//! the detour's calls left in it, which are the islands the game's own search finds, so the game's calls get the same
//! answers. An array the detour grew keeps its larger block, which the game's own appends then fill.

use std::cell::Cell;
use std::panic::{self, AssertUnwindSafe};

use super::replace::{self, Entry};
use super::{Filing, Lever, Manifolds};
use crate::game::bullet::AlignedArray;
use crate::game::bullet::islands::{self, CollisionObject, IslandManager, PersistentManifold};

/// # Safety
/// As for `Lever::run`, with `manifolds` read from its dispatcher.
pub(super) unsafe fn run(
    lever: &Lever<'_>,
    manager: *mut IslandManager,
    manifolds: Manifolds,
    entries: &mut Vec<Entry>,
    touched: &Cell<bool>,
) -> Filing {
    // SAFETY: the caller's contract.
    let slice = unsafe { manifolds.as_slice() };
    // SAFETY: as above.
    if !unsafe {
        replace::classify(
            slice,
            manifolds.dispatcher,
            lever.game.needs_response,
            entries,
        )
    } {
        return Filing::NullPointer;
    }
    // SAFETY: the game's island manager and the live bodies phase 1 found.
    let before = unsafe { Before::take(manager, entries) };
    touched.set(true);
    // Unwind safety: whatever the detour left is undone below before the game's function runs.
    // SAFETY: phase 1's entries for these manifolds.
    let ours = panic::catch_unwind(AssertUnwindSafe(|| unsafe {
        replace::apply(manager, slice, entries, lever.game)
    }));
    // SAFETY: the islands and bodies `before` read, on the game's calling thread inside its own call.
    let (by_ours, by_game) = unsafe {
        let by_ours = before.filing();
        before.restore();
        (lever.game.add_manifolds)(manager, manifolds.dispatcher);
        (by_ours, before.filing())
    };
    match ours {
        Ok(lost) => {
            let counter = if by_ours == by_game {
                &lever.counters.equal
            } else {
                &lever.counters.differ
            };
            counter.bump();
            Filing::Filed { lost }
        }
        // The game has already filed the call; the panic only stops the detour.
        Err(payload) => panic::resume_unwind(payload),
    }
}

type ManifoldArray = AlignedArray<*mut PersistentManifold>;

/// The islands' sizes and the bodies' activation fields before the detour filed the call.
struct Before {
    islands: Vec<(*mut ManifoldArray, i32)>,
    /// Every body of the call's manifolds, once.
    bodies: Vec<(*mut CollisionObject, (i32, u32))>,
}

/// What one filing left: for each active island the manifolds appended to it, and each body's activation fields.
#[derive(PartialEq, Eq)]
struct Filed {
    appended: Vec<Vec<*mut PersistentManifold>>,
    activations: Vec<(i32, u32)>,
}

impl Before {
    // # Safety
    // `manager` is the game's island manager, whose active islands are live, and `entries` hold live bodies.
    unsafe fn take(manager: *mut IslandManager, entries: &[Entry]) -> Self {
        // SAFETY: the caller's contract.
        let (count, islands) = unsafe { islands::array_parts(islands::active_islands(manager)) };
        let islands = (0..usize::try_from(count).unwrap_or(0))
            .map(|k| {
                // SAFETY: the active islands' own storage, `count` live islands long.
                let array = unsafe { islands::manifolds_of(*islands.add(k)) };
                // SAFETY: a live island's manifold array.
                (array, unsafe { islands::array_parts(array) }.0)
            })
            .collect();
        let mut bodies: Vec<_> = entries.iter().flat_map(Entry::bodies).collect();
        bodies.sort_unstable();
        bodies.dedup();
        let bodies = bodies
            .into_iter()
            // SAFETY: live bodies (the caller's contract).
            .map(|body| (body, unsafe { islands::activation(body) }))
            .collect();
        Self { islands, bodies }
    }

    // # Safety
    // The islands and bodies `take` read are still live.
    unsafe fn filing(&self) -> Filed {
        let appended = self
            .islands
            .iter()
            .map(|&(array, size)| {
                // SAFETY: the caller's contract.
                let (now, data) = unsafe { islands::array_parts(array) };
                // SAFETY: the array's own storage, `now` elements long.
                (size.max(0)..now)
                    .map(|k| unsafe { *data.add(k as usize) })
                    .collect()
            })
            .collect();
        let activations = self
            .bodies
            .iter()
            // SAFETY: the caller's contract.
            .map(|&(body, _)| unsafe { islands::activation(body) })
            .collect();
        Filed {
            appended,
            activations,
        }
    }

    // # Safety
    // As for `filing`, with nothing else touching them meanwhile.
    unsafe fn restore(&self) {
        for &(array, size) in &self.islands {
            // SAFETY: the caller's contract; the array held `size` elements before and holds at least as many now.
            unsafe { islands::set_size(array, size) };
        }
        for &(body, activation) in &self.bodies {
            // SAFETY: the caller's contract.
            unsafe { islands::set_activation(body, activation) };
        }
    }
}
