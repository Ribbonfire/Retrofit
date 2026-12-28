//! Counters of the ignored-touch lever: the pairs a contact query met, those left out, and check mode's comparison.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    IgnoredTouchCounters, IgnoredTouchSnapshot {
        /// Pairs met by the game's contact queries.
        pub met: Counter,
        /// Pairs with an object the query ignores. Check mode still lets the game compute them.
        pub left_out: Counter,
        /// Check mode: ignored pairs that left the query's answer unchanged, and those that changed it.
        pub equal: Counter,
        pub differed: Counter,
    }
}

pub static IGNORED_TOUCH: IgnoredTouchCounters = IgnoredTouchCounters::new();

impl IgnoredTouchSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!(
            "ignored touch {}, {} pairs tested, {} left out",
            mode.name(),
            self.met,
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
    fn the_part_counts_the_things_and_check_mode_adds_the_comparison() {
        let counters = IgnoredTouchCounters::new();
        counters.met.add(10);
        counters.left_out.add(9);
        assert_eq!(
            counters.snapshot().part(LeverMode::On),
            "ignored touch on, 10 pairs tested, 9 left out"
        );
        counters.equal.add(8);
        counters.differed.bump();
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            "ignored touch check, 10 pairs tested, 9 left out; against the game: 8 equal, 1 differ"
        );
    }
}
