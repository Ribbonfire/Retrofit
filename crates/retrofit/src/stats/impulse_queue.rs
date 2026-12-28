//! Counters of the impulse-queue lever: the turns whose impulses were handed over whole, and those left to the game's
//! copy.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    ImpulseQueueCounters, ImpulseQueueSnapshot {
        /// Turns whose queued impulses were handed over (on), or would have been (check).
        pub handed: Counter,
        /// Impulses in those turns.
        pub impulses: Counter,
        /// Turns with nothing queued.
        pub empty: Counter,
        /// Turns left to the game's copy: no room in front of the queued impulses, or a queue not laid out like the
        /// game's.
        pub refused: Counter,
        /// Check mode: turns after which the game held the impulses the hand-over would give, in the same order, or
        /// not.
        pub equal: Counter,
        pub differed: Counter,
    }
}

pub static IMPULSE_QUEUE: ImpulseQueueCounters = ImpulseQueueCounters::new();

impl ImpulseQueueSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!(
            "impulse queue {}, {} turns handed over whole ({} impulses), {} with nothing queued, {} left to the \
             game's copy",
            mode.name(),
            self.handed,
            self.impulses,
            self.empty,
            self.refused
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
    fn the_part_counts_the_turns_and_check_mode_adds_the_comparison() {
        let counters = ImpulseQueueCounters::new();
        counters.handed.add(40);
        counters.impulses.add(680_000);
        counters.empty.add(3);
        counters.refused.bump();
        let on = "impulse queue on, 40 turns handed over whole (680000 impulses), 3 with nothing queued, 1 left to the \
                  game's copy";
        assert_eq!(counters.snapshot().part(LeverMode::On), on);
        counters.equal.add(39);
        counters.differed.bump();
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            on.replace("queue on", "queue check") + "; against the game: 39 equal, 1 differ"
        );
    }
}
