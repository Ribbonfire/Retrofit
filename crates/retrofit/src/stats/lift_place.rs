//! Counters of the lift-place lever: how often the lift was tested for holding a creation, and check mode's comparison.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    LiftPlaceCounters, LiftPlaceSnapshot {
        /// Tests of whether the lift holds a creation.
        pub asked: Counter,
        /// Tests answered by the part that gave the last yes.
        pub again: Counter,
        /// Parts of the bodies searched in the other tests.
        pub shapes: Counter,
        /// Tests left to the game because its box functions did not behave as the lever expects.
        pub unproven: Counter,
        /// Check mode: answers that agreed with the game's, and those that did not.
        pub equal: Counter,
        pub differed: Counter,
    }
}

pub static LIFT_PLACE: LiftPlaceCounters = LiftPlaceCounters::new();

impl LiftPlaceSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!(
            "lift place {}, asked {} times, {} by the last part, {} parts gone through",
            mode.name(),
            self.asked,
            self.again,
            self.shapes
        );
        if self.unproven > 0 {
            text.push_str(&format!(
                ", {} left to the game: its box functions did not match Retrofit's",
                self.unproven
            ));
        }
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
    fn the_part_counts_the_asks_and_check_mode_adds_the_comparison() {
        let counters = LiftPlaceCounters::new();
        counters.asked.add(10);
        counters.again.add(9);
        counters.shapes.add(900);
        let on = "lift place on, asked 10 times, 9 by the last part, 900 parts gone through";
        assert_eq!(counters.snapshot().part(LeverMode::On), on);
        counters.equal.add(8);
        counters.differed.bump();
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            "lift place check, asked 10 times, 9 by the last part, 900 parts gone through; against the game: 8 equal, 1 differ"
        );
    }

    #[test]
    fn the_part_says_when_the_lever_does_nothing() {
        let counters = LiftPlaceCounters::new();
        counters.unproven.add(3);
        assert_eq!(
            counters.snapshot().part(LeverMode::On),
            "lift place on, asked 0 times, 0 by the last part, 0 parts gone through, 3 left to the game: its box functions did not match Retrofit's"
        );
    }
}
