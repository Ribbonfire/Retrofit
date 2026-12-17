//! Measures how long a game screen has been up in the current visit by summing the steps its per-frame update gets;
//! the main menu waits a second this way before its popup. A gap between updates means the screen was left and
//! re-entered, so the count restarts. A world's alert counts from the loading screen lifting instead (`hooks::alert`),
//! with steps capped the same way (`waited_after`).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

/// A gap this long between two updates starts a new visit: another screen ran in between, or this one was rebuilt.
/// Leaving and coming back loads a world or the menu, which takes longer; even a very slow world's frame is shorter.
const NEW_VISIT_MILLIS: u64 = 3000;
/// The most a single update counts for, so one slow first frame cannot use up the whole wait.
const LONGEST_STEP_SECONDS: f32 = 0.1;

/// One screen's visit. Only the main thread, which runs the screen's update, steps it.
pub struct Visit {
    /// Seconds spent in this visit, as f32 bits.
    time: AtomicU32,
    /// When the screen last updated, in milliseconds of `since_start`.
    last_update: AtomicU64,
}

impl Visit {
    pub const fn new() -> Self {
        Self {
            time: AtomicU32::new(0),
            last_update: AtomicU64::new(0),
        }
    }

    /// Records an update of `dt` seconds at `now` (monotonic milliseconds) and returns the seconds spent in the visit.
    pub fn step(&self, now: u64, dt: f32) -> f32 {
        let last = self.last_update.swap(now, Ordering::Relaxed);
        let before = if now.saturating_sub(last) >= NEW_VISIT_MILLIS {
            0.0
        } else {
            f32::from_bits(self.time.load(Ordering::Relaxed))
        };
        let time = waited_after(before, dt);
        self.time.store(time.to_bits(), Ordering::Relaxed);
        time
    }
}

/// Adds a step of `dt` seconds to `waited`, capped at `LONGEST_STEP_SECONDS`; a non-positive or non-finite step adds
/// nothing.
pub fn waited_after(waited: f32, dt: f32) -> f32 {
    if dt.is_finite() && dt > 0.0 {
        waited + dt.min(LONGEST_STEP_SECONDS)
    } else {
        waited
    }
}

/// Milliseconds since the first call, on a clock that only goes forward.
pub fn since_start() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    let start = *START.get_or_init(Instant::now);
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_counts_at_most_a_tenth_of_a_second_and_no_time_counts_as_none() {
        assert_eq!(waited_after(0.0, 0.016), 0.016);
        assert_eq!(
            waited_after(0.5, 7.0),
            0.6,
            "a long first frame counts as a tenth"
        );
        for nothing in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(waited_after(0.25, nothing), 0.25, "{nothing}");
        }
        let frames = (0..)
            .scan(0.0, |waited, _| {
                *waited = waited_after(*waited, 1.0 / 60.0);
                Some(*waited)
            })
            .position(|waited| waited >= 1.0)
            .expect("reached");
        assert!((59..=61).contains(&frames), "{frames} frames at 60 fps");
    }

    #[test]
    fn a_pause_starts_a_new_visit() {
        let visit = Visit::new();
        assert_eq!(visit.step(100, 0.1), 0.1);
        assert_eq!(visit.step(200, 0.1), 0.2);
        assert_eq!(
            visit.step(200 + NEW_VISIT_MILLIS - 1, 0.1),
            0.3,
            "just short of a pause"
        );
        assert_eq!(
            visit.step(200 + 2 * NEW_VISIT_MILLIS - 1, 0.1),
            0.1,
            "a pause: a new visit, with this step in it"
        );
    }

    #[test]
    fn frames_of_a_crawling_world_stay_one_visit_and_a_trip_through_a_load_starts_another() {
        let visit = Visit::new();
        assert_eq!(visit.step(1_000, 0.1), 0.1);
        assert_eq!(
            visit.step(3_500, 0.1),
            0.2,
            "a frame of two and a half seconds"
        );
        assert_eq!(visit.step(6_000, 0.1), 0.3);
        assert_eq!(
            visit.step(11_000, 0.1),
            0.1,
            "five seconds away: a new visit"
        );
    }
}
