//! The body-space solve on the J-form path.
//!
//! With the lever on, a call is solved in body space first, and the dense path (the split, then the whole call) takes
//! every call the body path does not answer, with the reason counted. In check mode the dense path answers and the
//! body path runs alongside it, so the log counts how often and how far the two differ, and how often by more than the
//! `Agreement` criterion allows. Both solve the same problem exactly with the same active-set rules over different
//! factorizations; the body path allows ten times the dense path's iterations per stage (a mass explosion's islands
//! need up to ~450), so in check mode it also answers calls the dense path gives up on. On a set of recorded game calls
//! the body path met the `Agreement` criterion against the game's answers on every one.

use retrofit_mlcp::{Agreement, BodySolver, SolveError};

use super::{JProblem, bit_equal};
use crate::config::LeverMode;
use crate::stats::BodyCounters;

/// The fewest rows a call needs for the body path to try it; below this the dense path is faster. Timed on recorded
/// game calls and on prefixes cut from large ones, the body path took 1.6-2.8 times as long at 24-96 rows, 1.11 at
/// 128, 0.93 at 144 (faster on 57 % of the calls there) and 0.61 at 256, and never more than 0.54 on whole calls of
/// 256 rows or more.
pub(crate) const MIN_ROWS: usize = 144;

/// The body path's mode, its size threshold and the counters it bumps, passed in so tests can use their own.
#[derive(Clone, Copy)]
pub(super) struct BodyLever<'a> {
    pub mode: LeverMode,
    pub counters: &'a BodyCounters,
    pub min_rows: usize,
}

impl BodyLever<'_> {
    /// Answers `call` into `x`. On: in body space, or by `dense` where that gives no answer. Check: by `dense`, with
    /// the body path solved alongside into `beside` and compared. Off: by `dense`. A call under `min_rows` goes to
    /// `dense` in either of the first two modes, and is counted.
    pub fn solve(
        self,
        body: &mut BodySolver,
        beside: &mut Vec<f32>,
        call: JProblem<'_>,
        x: &mut [f32],
        dense: impl FnOnce(&mut [f32]) -> Result<(), SolveError>,
    ) -> Result<(), SolveError> {
        if self.mode != LeverMode::Off && call.problem.n() < self.min_rows {
            self.counters.small.bump();
            return dense(x);
        }
        match self.mode {
            LeverMode::On if self.answer(body, call, x) => Ok(()),
            LeverMode::Check => {
                let answered = dense(x);
                self.check(body, beside, call, answered.is_ok().then_some(&*x));
                answered
            }
            LeverMode::On | LeverMode::Off => dense(x),
        }
    }

    // Answers the call into `x` in body space; returns false, leaving `x` untouched, when the dense path should answer.
    fn answer(self, body: &mut BodySolver, call: JProblem<'_>, x: &mut [f32]) -> bool {
        match body.solve(call.form, call.problem, call.cfm, x) {
            Ok(()) => {
                self.counters.solved.bump();
                true
            }
            Err(error) => {
                self.counters.handed_on(error);
                false
            }
        }
    }

    // Solves the call in body space into `beside` and counts how it compares with `dense`, the dense path's answer
    // (`None` when its solve failed), by the `Agreement` criterion with the body solve's stage-2 bounds, the way verify
    // mode judges our solver against the game. Answers that differ only in a zero's sign count as different, at a
    // relative difference of 0.
    fn check(
        self,
        body: &mut BodySolver,
        beside: &mut Vec<f32>,
        call: JProblem<'_>,
        dense: Option<&[f32]>,
    ) {
        beside.clear();
        beside.resize(call.problem.n(), 0.0);
        let solved = self.answer(body, call, beside);
        match (solved, dense) {
            (true, Some(dense)) => {
                if bit_equal(dense, beside) {
                    self.counters.equal.bump();
                } else {
                    let (lo, hi) = body.stage2_bounds();
                    let (relative, inside) = measured(call.problem.b(), dense, beside, lo, hi);
                    self.counters.differed(relative, inside);
                }
            }
            (true, None) => self.counters.gained.bump(),
            (false, Some(_)) => self.counters.lost.bump(),
            (false, None) => {}
        }
    }
}

// Measures `body` against `dense` by the `Agreement` criterion: the larger of its two relative differences, and
// whether the criterion holds.
fn measured(b: &[f32], dense: &[f32], body: &[f32], lo: &[f64], hi: &[f64]) -> (f64, bool) {
    let agreement = Agreement::measure(b, body, dense, lo, hi);
    (agreement.rel.max(agreement.rel_finite), agreement.matches())
}

#[cfg(test)]
mod tests;
