//! Counters of the trigger walk: the walks over a creation's parts in the water that skipped the kept parts, and those
//! left to the game.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    TriggerWalkCounters, TriggerWalkSnapshot {
        /// Walks that skipped the kept parts (on), or would have (check).
        pub walks: Counter,
        /// Parts skipped in them.
        pub kept: Counter,
        /// Parts passed to the game's leaf function in them.
        pub reached: Counter,
        /// Walks left to the game because fewer parts kept a point than did not.
        pub few_kept: Counter,
        /// Walks left to the game because the tree or the pairs were not linked the way the game links them.
        pub odd: Counter,
        /// Check mode: walks where the game made the planned leaf calls and left the kept points alone, and the others.
        pub equal: Counter,
        pub differed: Counter,
    }
}

pub static TRIGGER_WALK: TriggerWalkCounters = TriggerWalkCounters::new();

impl TriggerWalkSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!(
            "trigger walk {}, {} walks left out {} parts that keep their point and took {} to the game; {} with few \
             kept and {} oddly linked left to the game",
            mode.name(),
            self.walks,
            self.kept,
            self.reached,
            self.few_kept,
            self.odd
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
    fn the_part_counts_the_walks_and_check_mode_adds_the_comparison() {
        let counters = TriggerWalkCounters::new();
        counters.walks.add(40);
        counters.kept.add(628_000);
        counters.reached.add(17_200);
        counters.few_kept.add(3);
        counters.odd.bump();
        let on = "trigger walk on, 40 walks left out 628000 parts that keep their point and took 17200 to the game; 3 \
                  with few kept and 1 oddly linked left to the game";
        assert_eq!(counters.snapshot().part(LeverMode::On), on);
        counters.equal.add(39);
        counters.differed.bump();
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            on.replace("walk on", "walk check") + "; against the game: 39 equal, 1 differ"
        );
    }
}
