//! Counters of the buoyancy lever: the waters and parts it worked through, and check mode's comparison with the game.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    BuoyancyCounters, BuoyancySnapshot {
        /// Runs of the game's loop over the creations in one water.
        pub waters: Counter,
        /// Parts whose push was worked out in them.
        pub parts: Counter,
        /// Creations left to the game's loop.
        pub left: Counter,
        /// Check mode: pushes that matched the game's bit for bit, and those that did not.
        pub equal: Counter,
        pub differed: Counter,
    }
}

pub static BUOYANCY: BuoyancyCounters = BuoyancyCounters::new();

impl BuoyancySnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!(
            "buoyancy {}, {} parts in {} loops over a water",
            mode.name(),
            self.parts,
            self.waters
        );
        if self.left != 0 {
            text.push_str(&format!(", {} creations left to the game", self.left));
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
    fn the_part_counts_the_parts_and_check_mode_adds_the_comparison() {
        let counters = BuoyancyCounters::new();
        counters.waters.add(40);
        counters.parts.add(680_000);
        let on = "buoyancy on, 680000 parts in 40 loops over a water";
        assert_eq!(counters.snapshot().part(LeverMode::On), on);
        counters.left.bump();
        let on = format!("{on}, 1 creations left to the game");
        assert_eq!(counters.snapshot().part(LeverMode::On), on);
        counters.equal.add(9);
        counters.differed.bump();
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            on.replace("buoyancy on", "buoyancy check") + "; against the game: 9 equal, 1 differ"
        );
    }
}
