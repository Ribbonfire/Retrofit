//! Counters of the part cull: the parts tested against a view, and check mode's comparison with the game.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    PartCullCounters, PartCullSnapshot {
        /// Tasks run by the lever (on), or alongside the game (check). There is one per view and kind of group.
        pub tasks: Counter,
        /// Parts tested in them, and how many were visible.
        pub tested: Counter,
        pub seen: Counter,
        /// Check mode: tasks where the game listed the same parts in the same order, and those where it did not.
        pub equal: Counter,
        pub differed: Counter,
    }
}

pub static PART_CULL: PartCullCounters = PartCullCounters::new();

impl PartCullSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!(
            "part cull {}, {} tasks tested {} parts and found {} in sight",
            mode.name(),
            self.tasks,
            self.tested,
            self.seen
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
    fn the_part_counts_the_parts_and_check_mode_adds_the_comparison() {
        let counters = PartCullCounters::new();
        counters.tasks.add(12);
        counters.tested.add(348_000);
        counters.seen.add(41_000);
        let on = "part cull on, 12 tasks tested 348000 parts and found 41000 in sight";
        assert_eq!(counters.snapshot().part(LeverMode::On), on);
        counters.equal.add(11);
        counters.differed.bump();
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            on.replace("cull on", "cull check") + "; against the game: 11 equal, 1 differ"
        );
    }
}
