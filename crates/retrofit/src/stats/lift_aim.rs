//! Counters of the lift-aim lever: the part lists the lift's script requested, and check mode's comparison.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    LiftAimCounters, LiftAimSnapshot {
        /// Part lists of a body that the lift's script requested.
        pub lists: Counter,
        /// Lists left to the game because they held a part of another body.
        pub others: Counter,
        /// Parts in the remaining lists, and how many of them were kept, one per kind.
        pub parts: Counter,
        pub kinds: Counter,
        /// Check mode: lists where one part per kind gives the game's answer for all parts, and those where it does
        /// not.
        pub equal: Counter,
        pub differed: Counter,
    }
}

pub static LIFT_AIM: LiftAimCounters = LiftAimCounters::new();

impl LiftAimSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!(
            "lift aim {}, {} lists, {} left alone, {} parts of {} kinds",
            mode.name(),
            self.lists,
            self.others,
            self.parts,
            self.kinds
        );
        if mode == LeverMode::Check {
            text.push_str(&format!(
                "; against the game: {} equal, {} differ",
                self.equal, self.differed
            ));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_counts_the_lists_and_check_mode_adds_the_comparison() {
        let counters = LiftAimCounters::new();
        counters.lists.add(10);
        counters.others.bump();
        counters.parts.add(9000);
        counters.kinds.add(90);
        let on = "lift aim on, 10 lists, 1 left alone, 9000 parts of 90 kinds";
        assert_eq!(counters.snapshot().part(LeverMode::On), on);
        counters.equal.add(8);
        counters.differed.bump();
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            "lift aim check, 10 lists, 1 left alone, 9000 parts of 90 kinds; against the game: 8 equal, 1 differ"
        );
    }
}
