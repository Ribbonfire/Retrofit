//! Counters of the J-form split: which calls broke into independent parts, and in check mode how far the parts'
//! answer lay from the whole call's.

use super::counter::{Counter, Largest, counters};
use crate::config::LeverMode;

/// The largest relative difference allowed between a part-by-part answer and the whole call's. Measured differences
/// stayed at or below 2.8e-8.
const SPLIT_BOUND: f64 = 1e-6;

counters! {
    SplitCounters, SplitSnapshot {
        /// J-form calls solved part by part, and the parts they fell into.
        pub solved: Counter,
        pub parts: Counter,
        /// Calls solved whole: one part, a limit dependency joining two parts, or a part whose solve failed.
        pub one_part: Counter,
        pub crossing: Counter,
        pub failed: Counter,
        /// Check mode: calls whose parts' answer equals the whole call's bit for bit, or not, and how many differ by
        /// more than `SPLIT_BOUND`.
        pub equal: Counter,
        pub differ: Counter,
        pub over_bound: Counter,
        /// The largest relative difference seen.
        largest: Largest,
        /// Check mode: the parts failed where the whole solved, or answered where the whole failed.
        pub lost: Counter,
        pub gained: Counter,
    }
}

pub static SPLIT: SplitCounters = SplitCounters::new();

impl SplitCounters {
    /// Counts a call whose parts' answer differs from the whole's by `relative` (non-negative, infinite for a NaN).
    pub fn differed(&self, relative: f64) {
        self.differ.bump();
        if relative > SPLIT_BOUND {
            self.over_bound.bump();
        }
        self.largest.show(relative);
    }
}

impl SplitSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let calls = self.solved + self.one_part + self.crossing + self.failed;
        let mut text = format!(
            "split {}, {} of {calls} calls solved in parts ({} parts); whole: {} one part, {} with a dependency \
             across parts, {} with a failed part",
            mode.name(),
            self.solved,
            self.parts,
            self.one_part,
            self.crossing,
            self.failed
        );
        if mode == LeverMode::Check {
            text.push_str(&format!(
                "; against the whole: {} equal, {} differ (largest rel {:.1e}, {} over {SPLIT_BOUND:.0e}), {} lost \
                 where the whole solved, {} answered where the whole failed",
                self.equal,
                self.differ,
                f64::from_bits(self.largest),
                self.over_bound,
                self.lost,
                self.gained
            ));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_largest_difference_only_grows_and_an_infinite_one_is_kept() {
        let counters = SplitCounters::new();
        counters.differed(1e-7);
        counters.differed(1e-9);
        assert_eq!(f64::from_bits(counters.snapshot().largest), 1e-7);
        counters.differed(f64::INFINITY);
        counters.differed(1e-3);
        assert_eq!(f64::from_bits(counters.snapshot().largest), f64::INFINITY);
        assert_eq!(counters.over_bound.get(), 2);
    }
}
