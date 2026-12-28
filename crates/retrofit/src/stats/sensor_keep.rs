//! Counters of the sensor-keep lever: the sensors' sweeps, those answered from memory, and check mode's comparison.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    SensorKeepCounters, SensorKeepSnapshot {
        /// Looks of sensors, each of which asks for one sweep.
        pub looks: Counter,
        /// Looks that found the last look's bodies in the same places and reused its answer.
        pub kept: Counter,
        /// Looks left to the game because something other than a creation was in the way.
        pub others: Counter,
        /// Shapes assigned to bodies. Each one drops every kept answer.
        pub shapes: Counter,
        /// Check mode: kept answers that agreed with the game's, and those that did not.
        pub equal: Counter,
        pub differed: Counter,
    }
}

pub static SENSOR_KEEP: SensorKeepCounters = SensorKeepCounters::new();

impl SensorKeepSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!(
            "sensor keep {}, {} looks, {} reused, {} left to the game, {} shape changes",
            mode.name(),
            self.looks,
            self.kept,
            self.others,
            self.shapes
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
    fn the_part_counts_the_looks_and_check_mode_adds_the_comparison() {
        let counters = SensorKeepCounters::new();
        counters.looks.add(10);
        counters.kept.add(7);
        counters.others.add(2);
        counters.shapes.add(3);
        assert_eq!(
            counters.snapshot().part(LeverMode::On),
            "sensor keep on, 10 looks, 7 reused, 2 left to the game, 3 shape changes"
        );
        counters.equal.add(6);
        counters.differed.bump();
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            "sensor keep check, 10 looks, 7 reused, 2 left to the game, 3 shape changes; against the game: 6 equal, 1 differ"
        );
    }
}
