//! Counters of the trigger-once lever: the calls that compute a creation's contacts with the water, both the physics
//! step's and the water's own.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    TriggerOnceCounters, TriggerOnceSnapshot {
        /// The physics step's calls that were left out (on) or would have been (check).
        pub left_out: Counter,
        /// The water's own calls that ran as usual.
        pub own: Counter,
        /// The water's own calls left out because the creation surely touches it (on), or that would have been (check).
        pub touching: Counter,
        /// Check mode: times the game asked for the points of a pair whose last call would have been left out.
        pub asked: Counter,
        /// Check mode: creations assumed to touch the water that did not.
        pub lost: Counter,
    }
}

pub static TRIGGER_ONCE: TriggerOnceCounters = TriggerOnceCounters::new();

impl TriggerOnceSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!(
            "trigger once {}, {} calls of the physics step left out, {} of the water's own made and {} left out",
            mode.name(),
            self.left_out,
            self.own,
            self.touching
        );
        if mode == LeverMode::Check {
            text.push_str(&format!(
                "; the game asked for {} of the step's, and {} of the water's did not touch",
                self.asked, self.lost
            ));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_counts_the_calls_and_check_mode_adds_the_asked() {
        let counters = TriggerOnceCounters::new();
        counters.left_out.add(1200);
        counters.own.add(1);
        counters.touching.add(1201);
        let on = "trigger once on, 1200 calls of the physics step left out, 1 of the water's own made and 1201 left \
                  out";
        assert_eq!(counters.snapshot().part(LeverMode::On), on);
        counters.asked.add(2);
        counters.lost.add(3);
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            on.replace("once on", "once check")
                + "; the game asked for 2 of the step's, and 3 of the water's did not touch"
        );
    }
}
