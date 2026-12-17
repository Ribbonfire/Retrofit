//! The two phases. Of everything the game's loop reads, only the bodies' activation states can change inside it:
//! activate writes a body's state and deactivation time, and nothing in the loop writes a body's flags or island tag,
//! the dispatcher's manifold array, or a manifold's bodies; needsResponse reads only flags. So phase 1 can read the
//! bodies, needsResponse and the island id of every manifold up front, and phase 2 decides on each body's current
//! state, as the loop does.

use super::Game;
use crate::game::bullet::islands::{
    self, CollisionObject, Dispatcher, ISLAND_SLEEPING, IslandManager, KINEMATIC_OBJECT,
    NO_CONTACT_RESPONSE, NeedsResponseFn, PersistentManifold,
};

/// What phase 1 read from one manifold.
#[derive(Clone, Copy)]
pub(super) struct Entry {
    body0: *mut CollisionObject,
    body1: *mut CollisionObject,
    /// body0's island tag, or body1's when body0's is negative: the island the manifold belongs to.
    island: i32,
    respond: bool,
}

impl Entry {
    pub fn bodies(&self) -> [*mut CollisionObject; 2] {
        [self.body0, self.body1]
    }
}

/// Phase 1: fills `entries` with one entry per manifold, in order. Returns false at the first null manifold or body:
/// the game's loop reads through a null manifold, and through a null body next to an awake one, so such a call is left
/// to the game entirely.
///
/// # Safety
/// `manifolds` are the dispatcher's, each null or live with bodies null or live; `needs_response` is the dispatcher's
/// own (it reads only the bodies' flags).
pub(super) unsafe fn classify(
    manifolds: &[*mut PersistentManifold],
    dispatcher: *mut Dispatcher,
    needs_response: NeedsResponseFn,
    entries: &mut Vec<Entry>,
) -> bool {
    entries.clear();
    entries.reserve(manifolds.len());
    for &manifold in manifolds {
        if manifold.is_null() {
            return false;
        }
        // SAFETY: a live manifold.
        let (body0, body1) = unsafe { islands::bodies(manifold) };
        if body0.is_null() || body1.is_null() {
            return false;
        }
        // SAFETY: live bodies, and the dispatcher's own needsResponse on them.
        let (tag0, respond) = unsafe {
            (
                islands::island_tag(body0),
                needs_response(dispatcher, body0, body1),
            )
        };
        let island = if tag0 >= 0 {
            tag0
        } else {
            // SAFETY: as above.
            unsafe { islands::island_tag(body1) }
        };
        entries.push(Entry {
            body0,
            body1,
            island,
            respond,
        });
    }
    true
}

/// Phase 2: the game's loop over `entries` on the bodies' current states, in index order. Returns the number of
/// manifolds a failed allocation left out of their islands.
///
/// # Safety
/// `entries` are phase 1's for `manifolds`, and `manager` is the island manager `game.get_island` expects.
pub(super) unsafe fn apply(
    manager: *mut IslandManager,
    manifolds: &[*mut PersistentManifold],
    entries: &[Entry],
    game: &Game,
) -> u64 {
    let mut lost = 0;
    for (&manifold, entry) in manifolds.iter().zip(entries) {
        let (body0, body1) = (entry.body0, entry.body1);
        // SAFETY: phase 1 found both bodies live.
        if unsafe { asleep(body0) && asleep(body1) } {
            continue;
        }
        // SAFETY: as above; the game's activate on a live body, as its loop calls it.
        unsafe {
            if wakes_its_partner(body0) {
                (game.activate)(body1, false);
            }
            if wakes_its_partner(body1) {
                (game.activate)(body0, false);
            }
        }
        if !entry.respond {
            continue;
        }
        // SAFETY: the game's getIsland on its island manager.
        let island = unsafe { (game.get_island)(manager, entry.island) };
        if island.is_null() {
            continue;
        }
        // SAFETY: a live island's manifold array, grown through the game's allocator the way the game grows it.
        if unsafe { islands::push_back(islands::manifolds_of(island), manifold, game.allocator) }
            .is_err()
        {
            lost += 1;
        }
    }
    lost
}

// # Safety
// `body` is live.
unsafe fn asleep(body: *const CollisionObject) -> bool {
    // SAFETY: the caller's contract.
    unsafe { islands::activation_state(body) == ISLAND_SLEEPING }
}

// Whether `body` is an awake kinematic body that responds to contacts, in which case the loop wakes the other body of
// its manifold.
//
// # Safety
// `body` is live.
unsafe fn wakes_its_partner(body: *const CollisionObject) -> bool {
    // SAFETY: the caller's contract.
    let flags = unsafe { islands::flags(body) };
    // SAFETY: as above.
    flags & KINEMATIC_OBJECT != 0 && flags & NO_CONTACT_RESPONSE == 0 && !unsafe { asleep(body) }
}
