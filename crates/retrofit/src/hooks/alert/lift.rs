//! Tracks whether a world is still behind its loading screen, and how long it has been visible since the screen lifted.
//!
//! PlayState's update also runs under the screen, for the seconds the world takes to load after "Start state: Game", so
//! the alert counts from the lift instead. PlayState's start covers the world as it begins to load; PlayState's lifted
//! handler, which the main loop calls once as it hides the screen, uncovers it.

use std::sync::atomic::{AtomicU32, Ordering};

use crate::hooks::visit::waited_after;

/// The stored bits while covered: a NaN, which `waited_after` never returns.
const COVERED: u32 = u32::MAX;

/// Seconds since the lift as f32 bits, or `COVERED`.
pub struct Lift(AtomicU32);

impl Lift {
    /// Starts covered: no world has lifted its screen yet.
    pub const fn new() -> Self {
        Self(AtomicU32::new(COVERED))
    }

    /// A world begins to load behind the loading screen.
    pub fn cover(&self) {
        self.0.store(COVERED, Ordering::Relaxed);
    }

    /// The loading screen is gone and the world is visible from now on.
    pub fn lift(&self) {
        self.0.store(0.0_f32.to_bits(), Ordering::Relaxed);
    }

    /// Advances by an update of `dt` seconds and returns how long the world has been visible, or `None` while it is
    /// covered.
    ///
    /// Updates and the lift run on the main thread, but the game reaches the state switch that covers from two places,
    /// and the thread of one of them has not been traced. So the write is a compare-exchange: a cover or lift that
    /// lands between the read and the write wins, and this update counts nothing.
    pub fn step(&self, dt: f32) -> Option<f32> {
        let before = self.0.load(Ordering::Relaxed);
        if before == COVERED {
            return None;
        }
        let since = waited_after(f32::from_bits(before), dt);
        self.0
            .compare_exchange(
                before,
                since.to_bits(),
                Ordering::Relaxed,
                Ordering::Relaxed,
            )
            .ok()
            .map(|_| since)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_world_counts_nothing_until_its_screen_lifts_and_again_after_the_next_cover() {
        let lift = Lift::new();
        assert_eq!(lift.step(0.5), None, "no world lifted yet");
        lift.lift();
        assert_eq!(lift.step(0.0625), Some(0.0625));
        assert_eq!(lift.step(0.0625), Some(0.125));
        lift.cover();
        assert_eq!(lift.step(0.0625), None, "the next world loads");
        assert_eq!(lift.step(0.0625), None);
        lift.lift();
        assert_eq!(lift.step(0.0625), Some(0.0625), "counted from its own lift");
    }

    #[test]
    fn a_lift_counts_from_zero_again_and_a_step_counts_as_the_visit_counts_it() {
        let lift = Lift::new();
        lift.lift();
        assert_eq!(lift.step(7.0), Some(0.1), "a long frame counts a tenth");
        for nothing in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(lift.step(nothing), Some(0.1), "{nothing}");
        }
        lift.lift();
        assert_eq!(lift.step(0.0625), Some(0.0625), "a second lift starts over");
    }
}
