//! Counters of the body index: body lookups by id answered from a thread's map, those left to the game's scan, and
//! how often a thread rebuilt its map. In check mode the scan answers every lookup and the index counts how many the
//! map would have answered with a different entry.
//!
//! Each thread adds its lookups in batches, so the counts trail by fewer than 4096 lookups per thread.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    BodyIndexCounters, BodyIndexSnapshot {
        /// Lookups the map answered (on), or would have answered (check).
        pub indexed: Counter,
        /// Lookups answered by the game's scan: the id absent from the map, or a span holding one id twice.
        pub scanned: Counter,
        /// Times a thread built its map anew: the world or its entry span changed, or a scan found an id the map
        /// lacked.
        pub rebuilt: Counter,
        /// Check mode: lookups where the map named a different entry from the scan's.
        pub differed: Counter,
    }
}

pub static BODY_INDEX: BodyIndexCounters = BodyIndexCounters::new();

impl BodyIndexSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        if mode == LeverMode::Check {
            return format!(
                "body index check, the game's scan on every lookup: {} the map would answer, {} of them with another \
                 entry, {} only the scan could, {} rebuilds",
                self.indexed, self.differed, self.scanned, self.rebuilt
            );
        }
        format!(
            "body index {}, {} lookups from the map, {} by the game's scan, {} rebuilds",
            mode.name(),
            self.indexed,
            self.scanned,
            self.rebuilt
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_counts_mapped_and_scanned_lookups_and_check_mode_its_comparison() {
        let counters = BodyIndexCounters::new();
        counters.indexed.add(9000);
        counters.scanned.add(12);
        counters.rebuilt.add(3);
        assert_eq!(
            counters.snapshot().part(LeverMode::On),
            "body index on, 9000 lookups from the map, 12 by the game's scan, 3 rebuilds"
        );
        counters.differed.add(1);
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            "body index check, the game's scan on every lookup: 9000 the map would answer, 1 of them with another \
             entry, 12 only the scan could, 3 rebuilds"
        );
    }
}
