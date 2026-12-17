//! The m_A matrices that createMLCPFast left unformed because their formation was skipped, each tracked from its
//! formation site to the solveMLCP call that consumes it.
//!
//! Each matrix gets a slot that is claimed and released with atomics, so it works whichever threads the formation and
//! the call run on, and no physics thread ever waits on a lock. An entry also stores what the skipped formation would
//! have used, the CFM added to A's diagonal and the rows per contact, which the call needs to see A as the game would
//! have formed it.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// Room for matrices unformed at the same time: one per solver object between its formation and its call, so at most
/// one per physics thread. The game's job system runs about 96 threads on a 16-thread CPU.
pub const CAPACITY: usize = 256;

// Marks a slot being filled; never a matrix address, which is 8-aligned.
const CLAIMED: usize = 1;

/// What one skipped formation would have used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pending {
    pub cfm: f32,
    pub contact_rows: u32,
}

impl Pending {
    fn pack(self) -> u64 {
        (u64::from(self.cfm.to_bits()) << 32) | u64::from(self.contact_rows)
    }

    fn unpack(packed: u64) -> Self {
        Self {
            cfm: f32::from_bits((packed >> 32) as u32),
            contact_rows: packed as u32,
        }
    }
}

/// Every slot is in use, so the matrix was not recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full;

struct Slot {
    // 0 when free, CLAIMED while being filled, otherwise the matrix's address.
    key: AtomicUsize,
    pending: AtomicU64,
}

pub struct Table<const N: usize> {
    slots: [Slot; N],
}

pub static UNFORMED: Table<CAPACITY> = Table::new();

impl<const N: usize> Table<N> {
    pub const fn new() -> Self {
        Self {
            slots: [const {
                Slot {
                    key: AtomicUsize::new(0),
                    pending: AtomicU64::new(0),
                }
            }; N],
        }
    }

    /// Records the matrix at `a` as unformed. The caller has already taken any earlier record of `a`, and one
    /// matrix's formation never runs twice at once (its solver object is inside createMLCPFast), so no other thread
    /// records or takes `a` meanwhile and `a` occupies at most one slot.
    pub fn record(&self, a: usize, pending: Pending) -> Result<(), Full> {
        for slot in &self.slots {
            if slot
                .key
                .compare_exchange(0, CLAIMED, Ordering::Acquire, Ordering::Relaxed)
                .is_ok()
            {
                slot.pending.store(pending.pack(), Ordering::Relaxed);
                // Release: a reader that sees the key as `a` also sees the pending value stored before it.
                slot.key.store(a, Ordering::Release);
                return Ok(());
            }
        }
        Err(Full)
    }

    /// Removes the matrix at `a`, if recorded, and returns what its formation used.
    pub fn take(&self, a: usize) -> Option<Pending> {
        for slot in &self.slots {
            if slot.key.load(Ordering::Acquire) == a {
                let pending = Pending::unpack(slot.pending.load(Ordering::Relaxed));
                if slot
                    .key
                    .compare_exchange(a, 0, Ordering::AcqRel, Ordering::Relaxed)
                    .is_ok()
                {
                    return Some(pending);
                }
            }
        }
        None
    }

    pub fn contains(&self, a: usize) -> bool {
        self.slots
            .iter()
            .any(|slot| slot.key.load(Ordering::Acquire) == a)
    }

    /// The number of slots in use, each read once: a snapshot that other threads may already be changing.
    pub fn held(&self) -> usize {
        self.slots
            .iter()
            .filter(|slot| slot.key.load(Ordering::Relaxed) != 0)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;

    use super::*;

    const PENDING: Pending = Pending {
        cfm: 4e-4,
        contact_rows: 3,
    };

    #[test]
    fn a_record_is_seen_until_it_is_taken_once() {
        let table = Table::<4>::new();
        assert_eq!(table.record(0x1000, PENDING), Ok(()));
        assert!(table.contains(0x1000));
        assert!(!table.contains(0x2000));
        assert_eq!(table.take(0x1000), Some(PENDING));
        assert_eq!(table.take(0x1000), None);
        assert!(!table.contains(0x1000));
    }

    #[test]
    fn a_full_table_refuses_and_a_taken_slot_is_free_again() {
        let table = Table::<2>::new();
        assert_eq!(table.held(), 0);
        assert!(table.record(0x1000, PENDING).is_ok());
        assert!(table.record(0x2000, PENDING).is_ok());
        assert_eq!(table.held(), 2);
        assert_eq!(table.record(0x3000, PENDING), Err(Full));
        assert!(table.take(0x1000).is_some());
        assert_eq!(table.held(), 1);
        assert_eq!(table.record(0x3000, PENDING), Ok(()));
    }

    #[test]
    fn threads_record_and_take_their_own_matrices_without_losing_one() {
        let table = Arc::new(Table::<16>::new());
        let workers: Vec<_> = (1..=8usize)
            .map(|worker| {
                let table = Arc::clone(&table);
                thread::spawn(move || {
                    let a = worker * 0x1000;
                    for round in 0..10_000u32 {
                        let pending = Pending {
                            cfm: round as f32,
                            contact_rows: worker as u32,
                        };
                        assert_eq!(table.record(a, pending), Ok(()));
                        assert_eq!(table.take(a), Some(pending));
                    }
                })
            })
            .collect();
        for worker in workers {
            worker.join().expect("no worker panicked");
        }
        assert!((1..=8usize).all(|worker| !table.contains(worker * 0x1000)));
    }
}
