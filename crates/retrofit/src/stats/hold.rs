//! The motor hold's counters: what the rule judged at each wake and what the stub dropped.

use super::counter::{Counter, Gauge, counters};
use crate::config::HoldMode;

counters! {
    HoldCounters, HoldSnapshot {
        /// Bearings judged at the rbA wake, those found holding, and how many of the holding ones the rule judged by
        /// a hold loop's setpoint.
        pub bearing_judged: Counter,
        pub bearing_holding: Counter,
        pub bearing_by_setpoint: Counter,
        /// rbB wakes, which reuse the rbA wake's decision.
        pub bearing_second: Counter,
        /// Bearing wakes dropped, rbA and rbB.
        pub bearing_dropped: Counter,
        pub piston_judged: Counter,
        pub piston_holding: Counter,
        pub piston_dropped: Counter,
        pub panicked: Counter,
        /// Wakes kept because a panic or the kill switch turned the hold off.
        pub kept_off: Counter,
        /// Wakes kept while the player had the speed-ups off (see `speed_up`).
        pub kept_paused: Counter,
        joints: Gauge,
        worlds_left: Gauge,
    }
}

pub static HOLD: HoldCounters = HoldCounters::new();

impl HoldCounters {
    /// Records how many joints the rule keeps a history for, and how many world loads have restarted its table.
    pub fn set_joints(&self, joints: usize, worlds_left: u64) {
        self.joints.set(joints as u64);
        self.worlds_left.set(worlds_left);
    }
}

impl HoldSnapshot {
    pub fn line(&self, mode: HoldMode) -> String {
        let mut line = format!(
            "hold: {}, bearings {} judged, {} holding ({} by a hold loop's setpoint), {} wakes dropped of {}; \
             pistons {} judged, {} holding, {} wakes dropped; {} joints tracked",
            mode.name(),
            self.bearing_judged,
            self.bearing_holding,
            self.bearing_by_setpoint,
            self.bearing_dropped,
            self.bearing_judged + self.bearing_second,
            self.piston_judged,
            self.piston_holding,
            self.piston_dropped,
            self.joints
        );
        if self.worlds_left > 0 {
            line.push_str(&format!(
                " (started over at {} world load(s))",
                self.worlds_left
            ));
        }
        let off_after = match (self.panicked, self.kept_off) {
            (0, 0) => None,
            (0, _) => Some("the kill switch"),
            _ => Some("a panic"),
        };
        if let Some(what) = off_after {
            line.push_str(&format!(
                "; off after {what}, {} wakes kept since",
                self.kept_off
            ));
        }
        if self.kept_paused > 0 {
            line.push_str(&format!(
                "; {} wakes kept while the speed-up was switched off",
                self.kept_paused
            ));
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_counts_both_kinds_and_says_what_stopped_it() {
        let mut snapshot = HoldSnapshot {
            bearing_judged: 100,
            bearing_holding: 60,
            bearing_by_setpoint: 10,
            bearing_second: 100,
            bearing_dropped: 120,
            piston_judged: 40,
            piston_holding: 30,
            piston_dropped: 30,
            panicked: 0,
            kept_off: 0,
            kept_paused: 0,
            joints: 7,
            worlds_left: 0,
        };
        assert_eq!(
            snapshot.line(HoldMode::On),
            "hold: on, bearings 100 judged, 60 holding (10 by a hold loop's setpoint), 120 wakes dropped of 200; \
             pistons 40 judged, 30 holding, 30 wakes dropped; 7 joints tracked"
        );
        snapshot.worlds_left = 2;
        assert!(
            snapshot
                .line(HoldMode::On)
                .ends_with("; 7 joints tracked (started over at 2 world load(s))")
        );
        snapshot.kept_off = 9;
        assert!(
            snapshot
                .line(HoldMode::On)
                .ends_with("; off after the kill switch, 9 wakes kept since")
        );
        snapshot.panicked = 1;
        assert!(
            snapshot
                .line(HoldMode::Measure)
                .starts_with("hold: measure, ")
        );
        assert!(
            snapshot
                .line(HoldMode::Measure)
                .ends_with("; off after a panic, 9 wakes kept since")
        );
    }

    #[test]
    fn wakes_kept_while_paused_are_not_blamed_on_the_kill_switch() {
        let snapshot = HoldSnapshot {
            kept_paused: 4,
            ..HoldSnapshot::default()
        };
        let line = snapshot.line(HoldMode::On);
        assert!(line.ends_with("; 4 wakes kept while the speed-up was switched off"));
        assert!(!line.contains("off after"));
    }
}
