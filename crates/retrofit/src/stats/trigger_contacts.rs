//! Counters of the trigger-contact lever: contact points of no-response pairs whose material lookup it skipped, points
//! it passed to the game's lookup, and the physics inits after which it took over the callback. In check mode it also
//! counts the game's calls on no-response points that changed the point beyond its friction and restitution.
//!
//! Each physics thread adds its points in batches, so the two point counts trail by fewer than 4096 points per thread.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    TriggerContactCounters, TriggerContactSnapshot {
        /// Points of a no-response pair whose lookup was skipped (on).
        pub skipped: Counter,
        /// Points of every other pair, passed to the game's lookup.
        pub to_game: Counter,
        /// Check mode: points of a no-response pair the game's lookup ran on, and of those the calls that changed bytes
        /// of the point other than its combined friction and restitution.
        pub checked: Counter,
        pub changed_beyond: Counter,
        /// Physics inits after which the callback was pointed at the lever, those after which it held neither the
        /// game's lookup nor the lever, and those after which it could not be written.
        pub took_over: Counter,
        pub foreign: Counter,
        pub unwritable: Counter,
    }
}

pub static TRIGGER_CONTACTS: TriggerContactCounters = TriggerContactCounters::new();

impl TriggerContactSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!(
            "trigger contacts {}, {} points of no-response pairs skipped, {} to the game's lookup; taken over after {} \
             physics inits, {} held another callback, {} could not be written",
            mode.name(),
            self.skipped,
            self.to_game,
            self.took_over,
            self.foreign,
            self.unwritable
        );
        if mode == LeverMode::Check {
            text.push_str(&format!(
                "; the game's lookup on {} no-response points, {} changed more than friction and restitution",
                self.checked, self.changed_beyond
            ));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_counts_each_kind_of_point_and_check_mode_adds_the_comparison() {
        let counters = TriggerContactCounters::new();
        counters.skipped.add(900);
        counters.to_game.add(40);
        counters.took_over.add(2);
        counters.foreign.bump();
        counters.unwritable.add(3);
        assert_eq!(
            counters.snapshot().part(LeverMode::On),
            "trigger contacts on, 900 points of no-response pairs skipped, 40 to the game's lookup; taken over after 2 \
             physics inits, 1 held another callback, 3 could not be written"
        );
        counters.checked.add(7);
        counters.changed_beyond.add(3);
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            "trigger contacts check, 900 points of no-response pairs skipped, 40 to the game's lookup; taken over after \
             2 physics inits, 1 held another callback, 3 could not be written; the game's lookup on 7 no-response \
             points, 3 changed more than friction and restitution"
        );
    }
}
