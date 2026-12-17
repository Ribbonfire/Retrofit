//! Counters of the island lever: the calls it filed, and in check mode where its filing differed from the game's.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    ManifoldCounters, ManifoldSnapshot {
        /// Calls our code filed: into the game's islands (on), or beside the game's own filing (check).
        pub filed: Counter,
        /// Calls left whole to the game's function: a null body or manifold, a dispatcher whose slots are not
        /// ParallelDispatcher's, or our code off after a failed allocation or a panic.
        pub null_body: Counter,
        pub foreign_dispatcher: Counter,
        pub after_stop: Counter,
        /// Manifolds a failed allocation kept out of their island, and panics in our code. Either one switches our
        /// code off.
        pub alloc_failed: Counter,
        pub panicked: Counter,
        /// Check mode: calls where our filing left every island array and body state as the game's did, or not.
        pub equal: Counter,
        pub differ: Counter,
    }
}

pub static MANIFOLDS: ManifoldCounters = ManifoldCounters::new();

impl ManifoldSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let calls =
            self.filed + self.null_body + self.foreign_dispatcher + self.after_stop + self.panicked;
        let mut text = format!(
            "manifolds {}, {} of {calls} calls filed by ours; to the game: {} with a null body, {} with another \
             dispatcher, {} after ours stopped ({} manifolds lost to a failed allocation, {} panics)",
            mode.name(),
            self.filed,
            self.null_body,
            self.foreign_dispatcher,
            self.after_stop,
            self.alloc_failed,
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
