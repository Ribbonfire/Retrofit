//! Counters of the texture-mark lever: the levels of detail to mark, those left out, and check mode's comparison.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    TextureMarkCounters, TextureMarkSnapshot {
        /// Levels of detail the game went to mark while listing the parts in sight.
        pub levels: Counter,
        /// Levels already marked for the same list. Check mode still has the game mark them.
        pub left_out: Counter,
        /// Check mode: levels whose marks were as the lever expects, and the others.
        pub equal: Counter,
        pub differed: Counter,
    }
}

pub static TEXTURE_MARK: TextureMarkCounters = TextureMarkCounters::new();

impl TextureMarkSnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!(
            "texture mark {}, {} levels, {} left out",
            mode.name(),
            self.levels,
            self.left_out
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
    fn the_part_counts_the_levels_and_check_mode_adds_the_comparison() {
        let counters = TextureMarkCounters::new();
        counters.levels.add(10);
        counters.left_out.add(9);
        assert_eq!(
            counters.snapshot().part(LeverMode::On),
            "texture mark on, 10 levels, 9 left out"
        );
        counters.equal.add(8);
        counters.differed.add(2);
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            "texture mark check, 10 levels, 9 left out; against the game: 8 equal, 2 differ"
        );
    }
}
