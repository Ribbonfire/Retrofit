//! Counters of the row solve: the solves whose iterations the lever ran, those left to the game, and check mode's
//! comparison.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    RowSolveCounters, RowSolveSnapshot {
        /// Solves whose iterations the lever ran in place of the game (on) or alongside it (check).
        pub solves: Counter,
        /// Rows in those solves.
        pub rows: Counter,
        /// Solves with too few iterations to gain anything.
        pub short: Counter,
        /// Solves left to the game because its iteration does more than ours, or because the solver holds unexpected
        /// data.
        pub left: Counter,
        /// Check mode: solves where the game ended with the same velocities and impulses, and those where it did not.
        pub equal: Counter,
        pub differed: Counter,
    }
}

pub static ROW_SOLVE: RowSolveCounters = RowSolveCounters::new();

impl RowSolveSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!(
            "row solve {}, {} solves of {} rows; to the game: {} with few iterations, {} not of plain rows",
            mode.name(),
            self.solves,
            self.rows,
            self.short,
            self.left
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
    fn the_part_counts_the_solves_and_check_mode_adds_the_comparison() {
        let counters = RowSolveCounters::new();
        counters.solves.add(40);
        counters.rows.add(124_000);
        counters.short.add(3);
        counters.left.bump();
        let on = "row solve on, 40 solves of 124000 rows; to the game: 3 with few iterations, 1 not of plain rows";
        assert_eq!(counters.snapshot().part(LeverMode::On), on);
        counters.equal.add(39);
        counters.differed.bump();
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            on.replace("solve on", "solve check") + "; against the game: 39 equal, 1 differ"
        );
    }
}
