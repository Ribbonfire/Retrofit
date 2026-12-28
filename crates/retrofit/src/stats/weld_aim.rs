//! Counters of the weld-aim lever: the bodies the weld tool checked, and check mode's comparison.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    WeldAimCounters, WeldAimSnapshot {
        /// Bodies the weld tool checked.
        pub bodies: Counter,
        /// Parts the tool did not check in the order of a body's list, left to the game.
        pub others: Counter,
        /// Parts in those bodies, and how many kinds they came down to.
        pub parts: Counter,
        pub kinds: Counter,
        /// Check mode: bodies where one part per kind gives the game's answer, and those where it does not.
        pub equal: Counter,
        pub differed: Counter,
    }
}

pub static WELD_AIM: WeldAimCounters = WeldAimCounters::new();

impl WeldAimSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!(
            "weld aim {}, {} bodies, {} parts of {} kinds, {} left alone",
            mode.name(),
            self.bodies,
            self.parts,
            self.kinds,
            self.others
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
    fn the_part_counts_the_bodies_and_check_mode_adds_the_comparison() {
        let counters = WeldAimCounters::new();
        counters.bodies.add(10);
        counters.others.bump();
        counters.parts.add(9000);
        counters.kinds.add(90);
        let on = "weld aim on, 10 bodies, 9000 parts of 90 kinds, 1 left alone";
        assert_eq!(counters.snapshot().part(LeverMode::On), on);
        counters.equal.add(8);
        counters.differed.bump();
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            "weld aim check, 10 bodies, 9000 parts of 90 kinds, 1 left alone; against the game: 8 equal, 1 differ"
        );
    }
}
