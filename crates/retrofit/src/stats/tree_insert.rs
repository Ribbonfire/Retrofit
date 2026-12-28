//! Counters of the tree-insert lever: the leaves it placed, and check mode's comparison with the game.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    TreeInsertCounters, TreeInsertSnapshot {
        /// Leaves inserted into a tree that already had one.
        pub leaves: Counter,
        /// Check mode: tree levels walked for them.
        pub levels: Counter,
        /// Check mode: leaves the game placed next to the same sibling, and those it placed next to another.
        pub equal: Counter,
        pub differed: Counter,
    }
}

pub static TREE_INSERT: TreeInsertCounters = TreeInsertCounters::new();

impl TreeInsertSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!("tree insert {}, {} leaves", mode.name(), self.leaves);
        if mode == LeverMode::Check {
            text.push_str(&format!(
                ", {} levels; against the game: {} equal, {} differ",
                self.levels, self.equal, self.differed
            ));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_counts_the_leaves_and_check_mode_adds_the_comparison() {
        let counters = TreeInsertCounters::new();
        counters.leaves.add(10);
        let on = "tree insert on, 10 leaves";
        assert_eq!(counters.snapshot().part(LeverMode::On), on);
        counters.levels.add(600);
        counters.equal.add(9);
        counters.differed.bump();
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            "tree insert check, 10 leaves, 600 levels; against the game: 9 equal, 1 differ"
        );
    }
}
