//! Counters of the thruster-ray lever: the rays along the flames, those left out, and check mode's comparison.

use super::counter::{Counter, counters};
use crate::config::LeverMode;

counters! {
    ThrusterRayCounters, ThrusterRaySnapshot {
        /// Rays the thrusters were about to cast.
        pub rays: Counter,
        /// Rays of thrusters with nothing to show. Check mode still casts them.
        pub left_out: Counter,
        /// Check mode: such rays after which no effect showed, and those after which one did.
        pub equal: Counter,
        pub differed: Counter,
    }
}

pub static THRUSTER_RAY: ThrusterRayCounters = ThrusterRayCounters::new();

impl ThrusterRaySnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let mut text = format!(
            "thruster ray {}, {} rays, {} left out",
            mode.name(),
            self.rays,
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
    fn the_part_counts_the_rays_and_check_mode_adds_the_comparison() {
        let counters = ThrusterRayCounters::new();
        counters.rays.add(10);
        counters.left_out.add(9);
        assert_eq!(
            counters.snapshot().part(LeverMode::On),
            "thruster ray on, 10 rays, 9 left out"
        );
        counters.equal.add(8);
        counters.differed.bump();
        assert_eq!(
            counters.snapshot().part(LeverMode::Check),
            "thruster ray check, 10 rays, 9 left out; against the game: 8 equal, 1 differ"
        );
    }
}
