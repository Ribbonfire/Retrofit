//! Counters of the trigger-pair lever. The lever answers the convex-convex calls of a creation's part against water by
//! keeping the point the part's manifold already holds, and passes every other call to the game's narrowphase. In check
//! mode the game's narrowphase runs on every call, and the lever counts the calls it would have kept and, of those, the
//! ones the game's call left with no point.
//!
//! Each physics thread adds its calls in batches, so the kept and passed counts trail by fewer than 4096 calls per
//! thread.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    TriggerPairCounters, TriggerPairSnapshot {
        /// Calls the lever answered itself (on).
        pub kept: Counter,
        /// Calls of every other pair, which go to the game's processCollision in either mode.
        pub to_game: Counter,
        /// Check mode: calls the lever would have kept, all run by the game, and of those the ones after which the
        /// part's manifold held no point: keeping would have held on to a contact the game let go.
        pub checked: Counter,
        pub emptied: Counter,
    }
}

pub static TRIGGER_PAIRS: TriggerPairCounters = TriggerPairCounters::new();

impl TriggerPairSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        if mode == LeverMode::Check {
            return format!(
                "trigger pairs check, the game's narrowphase on every convex-convex call: {} it would keep, {} of them \
                 left with no point, {} it would pass on",
                self.checked, self.emptied, self.to_game
            );
        }
        format!(
            "trigger pairs {}, {} part-against-water calls kept their point, {} other convex-convex calls to the \
             game's narrowphase",
            mode.name(),
            self.kept,
            self.to_game
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_counts_kept_and_passed_calls_and_check_mode_its_comparison() {
        let counters = TriggerPairCounters::new();
        counters.kept.add(900);
        counters.to_game.add(40);
        assert_eq!(
            counters.snapshot().part(LeverMode::On),
            "trigger pairs on, 900 part-against-water calls kept their point, 40 other convex-convex calls to the \
             game's narrowphase"
        );
        counters.checked.add(7);
        counters.emptied.add(2);
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            "trigger pairs check, the game's narrowphase on every convex-convex call: 7 it would keep, 2 of them left \
             with no point, 40 it would pass on"
        );
    }
}
