//! Rule v4: whether a joint motor's wake can be dropped because the joint stands still under an unchanged command.
//! The rule is pure: the caller reads the game and passes in the tick, the command and the joint's coordinate.
//!
//! A joint HOLDS when its window covers `WINDOW_TICKS` (80 ticks, 2 s, Bullet's deactivation time), its strength
//! fields have been unchanged as long, and over the window it is
//! - still: a bearing's unwrapped angle moved less than `D` radians; a piston set no new record, i.e. its closest
//!   approach to the target over the last `QUARTER_TICKS` is no closer, less `D`, than any before them since its
//!   command epoch began (a new epoch starts at the first judgement, on a strength change, or when the target moves by
//!   more than `D`);
//! - steady: its target spread at most `D`, and its speed spread at most `D` / 2 s or, for a bearing in velocity mode
//!   last commanded by one of the game's hold loops (rule v2), the spread of its implied setpoint (angle + speed x one
//!   tick, the loop's own setpoint) at most `D`.
//!
//! For a joint that stays alive the rule decides exactly as the standalone hold (`vsr_hold`) does, which is the
//! version that was measured and play-tested: the comparisons, the float operations and the NaN paths are the same,
//! and where the spreads' arithmetic differs (`extremes`) no bound can tell them apart. Two NaN paths look odd and are
//! kept on purpose: a NaN command field in the middle of a window drops out of its spread (the spread restarts after
//! it), while a NaN coordinate stays in the unwrapped coordinate, so that joint never holds again in that world.
//!
//! Within a world a piston's history lasts as long as the piston: another id at the same address is a different
//! piston and starts from scratch. The standalone hold let it inherit the freed piston's closest approach, so a piston
//! still on its way could hold. A pause says nothing: a piston at its target wakes nothing and is not judged. A
//! bearing's history stays with its address.
//!
//! The standalone hold only ever measured one world per run, but the game restarts its tick at every world load (in a
//! sample of 1321 game logs the tick dropped back to 1 a total of 815 times, in 528 of them), and the new world's
//! joints may reuse the old ones' addresses. Their history would then keep them from holding for as long as the
//! previous world ran, one sample per tick. So when the tick goes back by more than a window, every joint is forgotten.

mod extremes;

use std::collections::{HashMap, VecDeque};
use std::f64::consts::TAU;

use extremes::Extremes;

use crate::game::joints::{BearingMotor, PistonMotor};

pub const WINDOW_TICKS: u32 = 80;
const WINDOW_SECONDS: f64 = 2.0;
const TICK_SECONDS: f64 = 0.025;
const QUARTER_TICKS: u32 = WINDOW_TICKS / 4;
/// The hold's distance d: radians for a bearing, the piston's own length unit for a piston.
pub const D: f64 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bearing,
    /// Its net object id, which the game never reuses within a session.
    Piston {
        id: u32,
    },
}

/// A joint's command, split by how it is compared: `strength` exactly, `speed` and `target` by their spread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Command {
    strength: [u8; 5],
    speed: f64,
    target: f64,
}

impl Command {
    /// Velocity mode: the angle-mode byte, the last of the strength fields, is 0.
    fn velocity_mode(&self) -> bool {
        self.strength[4] == 0
    }
}

impl From<&BearingMotor> for Command {
    fn from(motor: &BearingMotor) -> Self {
        let [a, b, c, d] = motor.impulse;
        Self {
            strength: [a, b, c, d, motor.angle_mode],
            speed: f64::from(motor.speed),
            target: motor.target,
        }
    }
}

impl From<&PistonMotor> for Command {
    fn from(motor: &PistonMotor) -> Self {
        let [a, b, c, d] = motor.force;
        Self {
            strength: [a, b, c, d, 0],
            speed: f64::from(motor.speed),
            target: f64::from(motor.target),
        }
    }
}

/// One judgement's outcome.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Judgement {
    /// The window covered `WINDOW_TICKS` with the strength unchanged; only then can the joint hold.
    pub covered: bool,
    pub holding: bool,
    /// Judged by rule v2's setpoint.
    pub by_setpoint: bool,
}

/// The part of a window sample the record test reads; the spreads keep the rest.
struct Sample {
    tick: u32,
    coord: f64,
    target: f64,
}

/// The spread of every field the rule bounds, over the joint's window.
#[derive(Default)]
struct Spreads {
    coord: Extremes,
    speed: Extremes,
    target: Extremes,
    /// Rule v2's implied setpoint: the coordinate plus the speed times one tick.
    setpoint: Extremes,
}

impl Spreads {
    fn push(&mut self, number: u64, coord: f64, command: &Command) {
        self.coord.push(number, coord);
        self.speed.push(number, command.speed);
        self.target.push(number, command.target);
        self.setpoint
            .push(number, coord + command.speed * TICK_SECONDS);
    }

    fn forget_before(&mut self, oldest: u64) {
        for field in [
            &mut self.coord,
            &mut self.speed,
            &mut self.target,
            &mut self.setpoint,
        ] {
            field.forget_before(oldest);
        }
    }
}

/// One joint's history.
struct Joint {
    kind: Kind,
    strength: [u8; 5],
    strength_since: u32,
    last_raw: f64,
    unwrapped: f64,
    samples: VecDeque<Sample>,
    /// The number the next sample gets in `spreads`: how many have ever been pushed.
    next_number: u64,
    spreads: Spreads,
    decided_at: u32,
    holding: bool,
    // The piston record test's command epoch: its target, the distances newer than QUARTER_TICKS, and the closest
    // older one.
    epoch_target: f64,
    pending: VecDeque<(u32, f64)>,
    best: f64,
}

impl Joint {
    /// A joint first judged at `now`.
    fn new(kind: Kind, now: u32, command: &Command, raw: f64) -> Self {
        Self {
            kind,
            strength: command.strength,
            strength_since: now,
            last_raw: raw,
            unwrapped: raw,
            samples: VecDeque::new(),
            next_number: 0,
            spreads: Spreads::default(),
            decided_at: 0,
            holding: false,
            epoch_target: command.target,
            pending: VecDeque::new(),
            best: f64::INFINITY,
        }
    }

    /// Judges the joint at tick `now` with coordinate `raw` (a bearing's hinge angle, a piston's stored length).
    /// `loop_sent` means the bearing's last setMotorVelocity came from one of the game's hold loops.
    fn judge(&mut self, now: u32, command: &Command, raw: f64, loop_sent: bool) -> Judgement {
        if self.strength != command.strength {
            self.strength = command.strength;
            self.strength_since = now;
        }
        let step = raw - self.last_raw;
        self.unwrapped += match self.kind {
            Kind::Bearing => step - TAU * (step / TAU).round(),
            Kind::Piston { .. } => step,
        };
        self.last_raw = raw;
        let pushed = self.samples.back().is_none_or(|s| s.tick != now);
        if pushed {
            self.samples.push_back(Sample {
                tick: now,
                coord: self.unwrapped,
                target: command.target,
            });
            self.spreads.push(self.next_number, self.unwrapped, command);
            self.next_number += 1;
        }
        if matches!(self.kind, Kind::Piston { .. }) {
            self.track_record(command, now, pushed);
        }
        while self.samples.len() >= 2 && self.samples[1].tick.saturating_add(WINDOW_TICKS) <= now {
            self.samples.pop_front();
        }
        self.spreads
            .forget_before(self.next_number - self.samples.len() as u64);
        let covered = self
            .samples
            .front()
            .is_some_and(|s| s.tick.saturating_add(WINDOW_TICKS) <= now)
            && self.strength_since.saturating_add(WINDOW_TICKS) <= now;
        let by_setpoint = self.kind == Kind::Bearing && command.velocity_mode() && loop_sent;
        let holding = covered && self.still(now) && self.steady(by_setpoint);
        self.decided_at = now;
        self.holding = holding;
        Judgement {
            covered,
            holding,
            by_setpoint,
        }
    }

    fn still(&self, now: u32) -> bool {
        match self.kind {
            Kind::Bearing => (0.0..D).contains(&self.spreads.coord.spread()),
            Kind::Piston { .. } => self.no_new_record(now),
        }
    }

    fn steady(&self, by_setpoint: bool) -> bool {
        let commanded = if by_setpoint {
            (0.0..=D).contains(&self.spreads.setpoint.spread())
        } else {
            (0.0..=D / WINDOW_SECONDS).contains(&self.spreads.speed.spread())
        };
        commanded && (0.0..=D).contains(&self.spreads.target.spread())
    }

    // The record test's bookkeeping, on every judgement of a piston. A new epoch starts at the first judgement, when
    // the force bytes change, or when the target moves by more than D; distances newer than QUARTER_TICKS wait in
    // `pending`.
    fn track_record(&mut self, command: &Command, now: u32, pushed: bool) {
        if self.strength_since == now || (command.target - self.epoch_target).abs() > D {
            self.epoch_target = command.target;
            self.best = f64::INFINITY;
            self.pending.clear();
        }
        if pushed {
            self.pending
                .push_back((now, (command.target - self.unwrapped).abs()));
        }
        while let Some(&(tick, distance)) = self.pending.front()
            && tick.saturating_add(QUARTER_TICKS) <= now
        {
            self.best = self.best.min(distance);
            self.pending.pop_front();
        }
    }

    // Whether the closest approach over the last QUARTER_TICKS is no closer, less D, than the epoch's before them.
    fn no_new_record(&self, now: u32) -> bool {
        let late = closest(&self.samples, |tick| {
            tick.saturating_add(QUARTER_TICKS) > now
        });
        self.best.is_finite() && late.is_finite() && late >= self.best - D
    }
}

// The closest |target - coord| over the samples whose tick passes `keep`: NaN once any of them is NaN, infinity if
// none passes.
fn closest(samples: &VecDeque<Sample>, keep: impl Fn(u32) -> bool) -> f64 {
    samples
        .iter()
        .filter(|s| keep(s.tick))
        .map(|s| (s.target - s.coord).abs())
        .fold(f64::INFINITY, |a, b| {
            if b.is_nan() || a.is_nan() {
                f64::NAN
            } else {
                a.min(b)
            }
        })
}

/// Every joint judged in this world, keyed by address.
#[derive(Default)]
pub struct Joints {
    joints: HashMap<usize, Joint>,
    /// The latest tick judged.
    latest: u32,
    /// How many times the tick went back by more than a window, each one a world load.
    worlds_left: u64,
}

impl Joints {
    /// Judges `joint` for the first wake of its vf27 call this tick.
    pub fn judge(
        &mut self,
        joint: usize,
        kind: Kind,
        now: u32,
        command: &Command,
        raw: f64,
        loop_sent: bool,
    ) -> Judgement {
        if now.saturating_add(WINDOW_TICKS) < self.latest {
            self.joints.clear();
            self.worlds_left += 1;
            self.latest = now;
        } else {
            self.latest = self.latest.max(now);
        }
        let first = || Joint::new(kind, now, command, raw);
        let history = self.joints.entry(joint).or_insert_with(first);
        if history.kind != kind {
            *history = first();
        }
        history.judge(now, command, raw, loop_sent)
    }

    /// The decision for the second wake of the same vf27 call (rbB after rbA): the first wake's, made this tick.
    pub fn second_wake(&self, joint: usize, now: u32) -> bool {
        self.joints
            .get(&joint)
            .is_some_and(|j| j.decided_at == now && j.holding)
    }

    pub fn len(&self) -> usize {
        self.joints.len()
    }

    /// Forgets every joint, as a world load does, without counting a load.
    pub fn forget(&mut self) {
        self.joints.clear();
    }

    /// The number of world loads that reset the table.
    pub fn worlds_left(&self) -> u64 {
        self.worlds_left
    }
}

#[cfg(test)]
mod tests;
