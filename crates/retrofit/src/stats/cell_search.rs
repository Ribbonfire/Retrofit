//! Counters of the cell-search lever: searches for a part in a ground square, the entries searched, and check mode's
//! comparison.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    CellSearchCounters, CellSearchSnapshot {
        /// Searches in a square that already has a list.
        pub searches: Counter,
        /// The combined length of the lists searched.
        pub entries: Counter,
        /// Check mode: searches that agreed with the game, and those that did not.
        pub equal: Counter,
        pub differed: Counter,
    }
}

pub static CELL_SEARCH: CellSearchCounters = CellSearchCounters::new();

impl CellSearchSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!(
            "cell search {}, {} searches among {} parts",
            mode.name(),
            self.searches,
            self.entries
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
    fn the_part_counts_the_searches_and_check_mode_adds_the_comparison() {
        let counters = CellSearchCounters::new();
        counters.searches.add(10);
        counters.entries.add(900);
        assert_eq!(
            counters.snapshot().part(LeverMode::On),
            "cell search on, 10 searches among 900 parts"
        );
        counters.equal.add(9);
        counters.differed.bump();
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            "cell search check, 10 searches among 900 parts; against the game: 9 equal, 1 differ"
        );
    }
}
