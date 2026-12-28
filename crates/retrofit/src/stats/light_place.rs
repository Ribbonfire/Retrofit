//! Counters of the light-place lever: the lamps visited, those left out, and check mode's comparison.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    LightPlaceCounters, LightPlaceSnapshot {
        /// Lamps visited in the game's walks over the controllers.
        pub lamps: Counter,
        /// Lamps whose light was already in place. Check mode still has the game work them out.
        pub left_out: Counter,
        /// Check mode: such lamps for which the game got the same place, and those for which it did not.
        pub equal: Counter,
        pub differed: Counter,
    }
}

pub static LIGHT_PLACE: LightPlaceCounters = LightPlaceCounters::new();

impl LightPlaceSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!(
            "light place {}, {} lamps, {} left out",
            mode.name(),
            self.lamps,
            self.left_out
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
    fn the_part_counts_the_lamps_and_check_mode_adds_the_comparison() {
        let counters = LightPlaceCounters::new();
        counters.lamps.add(10);
        counters.left_out.add(9);
        assert_eq!(
            counters.snapshot().part(LeverMode::On),
            "light place on, 10 lamps, 9 left out"
        );
        counters.equal.add(8);
        counters.differed.add(2);
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            "light place check, 10 lamps, 9 left out; against the game: 8 equal, 2 differ"
        );
    }
}
