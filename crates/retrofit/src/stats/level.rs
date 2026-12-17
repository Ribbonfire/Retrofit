//! Counters of the physics level and its stats line. The drop stubs in `hooks::physics_level` bump them with their own
//! `lock inc`.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::hooks::physics_level::RING_QWORDS;

/// Each field is an aligned u64 that the stubs address directly.
pub struct LevelCounters {
    /// Steps of a world at either Advanced level with its hung flag set: the game's rule switches each such world to
    /// its Smart level.
    pub world_hung: AtomicU64,
    /// Of those, the steps where a kept level stayed at Advanced.
    pub world_held: AtomicU64,
    /// Ticks that found a world's hung flag with the setting at either Advanced level. This is where the game logs
    /// "Physics hung!", shows its notice and saves the Smart level.
    pub setting_hung: AtomicU64,
    pub setting_held: AtomicU64,
    /// The last hung step's ring, as the step left it: four f32 step times in ms, then its u32 step count.
    pub ring: [AtomicU64; RING_QWORDS],
}

pub static LEVEL: LevelCounters = LevelCounters::new();

impl LevelCounters {
    pub const fn new() -> Self {
        Self {
            world_hung: AtomicU64::new(0),
            world_held: AtomicU64::new(0),
            setting_hung: AtomicU64::new(0),
            setting_held: AtomicU64::new(0),
            ring: [const { AtomicU64::new(0) }; RING_QWORDS],
        }
    }

    /// Reads the counters, tagged with whether the level is kept. A torn ring (a step copying it at the same moment)
    /// mixes the times of two hung steps.
    pub fn snapshot(&self, kept: bool) -> LevelSnapshot {
        let [first, second, _] = self
            .ring
            .each_ref()
            .map(|qword| qword.load(Ordering::Relaxed));
        let half = |qword: u64, high: bool| (if high { qword >> 32 } else { qword }) as u32;
        LevelSnapshot {
            kept,
            world_hung: self.world_hung.load(Ordering::Relaxed),
            world_held: self.world_held.load(Ordering::Relaxed),
            setting_hung: self.setting_hung.load(Ordering::Relaxed),
            setting_held: self.setting_held.load(Ordering::Relaxed),
            step_times: [
                half(first, false),
                half(first, true),
                half(second, false),
                half(second, true),
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LevelSnapshot {
    kept: bool,
    world_hung: u64,
    world_held: u64,
    setting_hung: u64,
    setting_held: u64,
    /// The f32 step times' bits, in the ring's order.
    step_times: [u32; 4],
}

impl LevelSnapshot {
    pub fn line(&self) -> String {
        let mode = if self.kept { "keep" } else { "auto" };
        let mut line = format!(
            "physics level: {mode}; hung steps at Advanced {}, held {}; drops of the setting {}, held {}",
            self.world_hung, self.world_held, self.setting_hung, self.setting_held
        );
        if self.world_hung > 0 {
            let [a, b, c, d] = self.step_times.map(f32::from_bits);
            line.push_str(&format!(
                "; the last hung step's four step times {a:.0}, {b:.0}, {c:.0}, {d:.0} ms"
            ));
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_gives_the_mode_and_both_drops_and_the_step_times_once_a_step_hung() {
        let counters = LevelCounters::new();
        assert_eq!(
            counters.snapshot(false).line(),
            "physics level: auto; hung steps at Advanced 0, held 0; drops of the setting 0, held 0"
        );
        counters.world_hung.store(3, Ordering::Relaxed);
        counters.world_held.store(2, Ordering::Relaxed);
        counters.setting_hung.store(1, Ordering::Relaxed);
        counters.setting_held.store(1, Ordering::Relaxed);
        let bits = |time: f32| u64::from(time.to_bits());
        counters.ring[0].store(bits(812.4) | bits(4210.0) << 32, Ordering::Relaxed);
        counters.ring[1].store(bits(95.1) | bits(90.6) << 32, Ordering::Relaxed);
        counters.ring[2].store(u64::MAX, Ordering::Relaxed);
        assert_eq!(
            counters.snapshot(true).line(),
            "physics level: keep; hung steps at Advanced 3, held 2; drops of the setting 1, held 1; the last hung \
             step's four step times 812, 4210, 95, 91 ms"
        );
    }

    #[test]
    fn a_switch_of_the_mode_alone_changes_the_snapshot() {
        let counters = LevelCounters::new();
        assert_ne!(counters.snapshot(false), counters.snapshot(true));
        assert_eq!(counters.snapshot(false), LevelSnapshot::default());
    }
}
