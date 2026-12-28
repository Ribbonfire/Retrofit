//! Check mode: runs the hand-over on copies of the queues' maps and the game's turn on the queues themselves, then
//! compares the impulses in `held`.

use std::slice;

use super::{Handover, Impulse, Queue, hand_over};
use crate::stats::ImpulseQueueCounters;

/// What `held` would contain after a hand-over.
pub enum Expected {
    Impulses(Vec<Impulse>),
    Nothing,
    Refused,
}

// A queue over its own copy of the map, pointing at the same blocks. `map` must outlive it.
//
// # Safety
// `queue` is a live deque or an empty one.
unsafe fn shadow(queue: &Queue, map: &mut Vec<*mut Impulse>) -> Queue {
    if !queue.map.is_null() {
        // SAFETY: a deque's map holds `slots` block pointers.
        map.extend_from_slice(unsafe { slice::from_raw_parts(queue.map, queue.slots) });
    }
    Queue {
        proxy: 0,
        map: if queue.map.is_null() {
            queue.map
        } else {
            map.as_mut_ptr()
        },
        slots: queue.slots,
        first: queue.first,
        len: queue.len,
    }
}

/// Runs the hand-over on copies of the three maps and reads the impulses it would pass on. The queues do not change.
///
/// # Safety
/// As for `hand_over`.
pub unsafe fn expected(sent: &Queue, held: &Queue, queued: &Queue) -> Expected {
    if !(sent.is_sound() && held.is_sound() && queued.is_sound()) {
        return Expected::Refused;
    }
    let mut maps = [Vec::new(), Vec::new(), Vec::new()];
    let [sent_map, held_map, queued_map] = &mut maps;
    // SAFETY: the caller's contract; the maps live to the end of this function.
    let (mut sent, mut held, mut queued) = unsafe {
        (
            shadow(sent, sent_map),
            shadow(held, held_map),
            shadow(queued, queued_map),
        )
    };
    // SAFETY: the copies are as valid as the originals, and the hand-over swaps pointers without writing an impulse.
    match unsafe { hand_over(&mut sent, &mut held, &mut queued) } {
        // SAFETY: every slot in use points at one of the game's live impulses.
        Handover::Handed(_) => Expected::Impulses(unsafe { impulses(&sent) }.collect()),
        Handover::Nothing => Expected::Nothing,
        Handover::Refused => Expected::Refused,
    }
}

// # Safety
// `queue` is sound, and its slots in use point at live impulses while the iterator runs.
unsafe fn impulses(queue: &Queue) -> impl Iterator<Item = Impulse> {
    // SAFETY: the caller's contract.
    (0..queue.len).map(|at| unsafe { **queue.slot(at) })
}

/// Counts whether `held`, as the game's turn left it, contains the expected impulses in the expected order.
pub fn compare(expected: &Expected, held: &Queue, counters: &ImpulseQueueCounters) {
    let expected = match expected {
        Expected::Impulses(impulses) => impulses,
        Expected::Nothing => return counters.empty.bump(),
        Expected::Refused => return counters.refused.bump(),
    };
    counters.handed.bump();
    counters.impulses.add(expected.len() as u64);
    // SAFETY: the game's own deque after its turn.
    let same = held.is_sound()
        && held.len == expected.len()
        && unsafe { impulses(held) }.zip(expected).all(|(game, ours)| {
            (game.body, game.vectors, game.flag) == (ours.body, ours.vectors, ours.flag)
        });
    if same {
        counters.equal.bump();
    } else {
        counters.differed.bump();
    }
}
