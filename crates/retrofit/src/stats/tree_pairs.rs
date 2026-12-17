//! Counters of the tree-pair lever: the calls it traversed, and in check mode where its leaf calls differed from the
//! game's.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    TreePairCounters, TreePairSnapshot {
        /// Calls our traversal handled: its leaf pairs went to the leaf callback (on), or were compared with the
        /// game's (check).
        pub traversed: Counter,
        /// The leaf calls those calls made.
        pub leaf_calls: Counter,
        /// Calls left whole to the game's traversal: an internal node with a null first child, a panic in our code
        /// (which switches it off), or our code already off after one.
        pub null_child: Counter,
        pub panicked: Counter,
        pub after_stop: Counter,
        /// Check mode: calls where our traversal collected the game's leaf calls in the game's order, or not.
        pub equal: Counter,
        pub differ: Counter,
    }
}

pub static TREE_PAIRS: TreePairCounters = TreePairCounters::new();

impl TreePairSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let calls = self.traversed + self.null_child + self.panicked + self.after_stop;
        let mut text = format!(
            "tree pairs {}, {} of {calls} calls traversed by ours ({} leaf calls); to the game: {} with a null child, \
             {} after ours stopped ({} panics)",
            mode.name(),
            self.traversed,
            self.leaf_calls,
            self.null_child,
            self.after_stop,
            self.panicked
        );
        if mode == LeverMode::Check {
            text.push_str(&format!(
                "; against the game: {} equal, {} differ",
                self.equal, self.differ
            ));
        }
        text
    }
}
