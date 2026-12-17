//! The split on the J-form path. With the lever on, a call whose blocks fall into independent parts is answered part
//! by part; in check mode the whole call answers and its parts are solved alongside, so the log counts how often and
//! how far the two differ. The parts' answers do not always match the whole's bit for bit: a part can take a
//! different active-set path, and on those calls the difference was measured at rounding level.

use retrofit_mlcp::{Elements, Parts, SolveError, Solver, Split};

use super::{JProblem, bit_equal};
use crate::config::LeverMode;
use crate::stats::SplitCounters;

/// The split's mode and the counters it bumps, passed in so tests can use their own.
#[derive(Clone, Copy)]
pub(super) struct SplitLever<'a> {
    pub mode: LeverMode,
    pub counters: &'a SplitCounters,
}

impl SplitLever<'_> {
    /// Answers `call` into `x`. On: part by part when it splits. Check: whole, with its parts solved alongside and
    /// compared. Otherwise whole. `matrix` is the call's A, for the whole solve.
    pub fn solve(
        self,
        solver: &mut Solver,
        parts: &mut Parts,
        call: JProblem<'_>,
        matrix: &mut impl Elements,
        x: &mut [f32],
    ) -> Result<(), SolveError> {
        match self.mode {
            LeverMode::On if self.answer(solver, parts, call, x) => Ok(()),
            LeverMode::Check => {
                let whole = solver.solve(matrix, call.problem, x);
                self.check(solver, parts, call, whole.is_ok().then_some(&*x));
                whole
            }
            LeverMode::On | LeverMode::Off => solver.solve(matrix, call.problem, x),
        }
    }

    // Answers the call into `x` part by part; returns false, leaving `x` untouched, when it should be solved whole.
    fn answer(
        self,
        solver: &mut Solver,
        parts: &mut Parts,
        call: JProblem<'_>,
        x: &mut [f32],
    ) -> bool {
        let split = parts.solve(solver, call.form, call.cfm, call.problem);
        self.count(split);
        let answered = matches!(split, Split::Answered { .. });
        if answered {
            x.copy_from_slice(parts.answer());
        }
        answered
    }

    // Solves the call's parts alongside `whole`, the whole call's answer (`None` when its solve failed), and counts how
    // the two compare. Answers that differ only in a zero's sign count as different, at a relative difference of 0.
    fn check(
        self,
        solver: &mut Solver,
        parts: &mut Parts,
        call: JProblem<'_>,
        whole: Option<&[f32]>,
    ) {
        let split = parts.solve(solver, call.form, call.cfm, call.problem);
        self.count(split);
        match (split, whole) {
            (Split::Answered { .. }, Some(whole)) => {
                if bit_equal(whole, parts.answer()) {
                    self.counters.equal.bump();
                } else {
                    self.counters.differed(parts.relative_difference(whole));
                }
            }
            (Split::Answered { .. }, None) => self.counters.gained.bump(),
            (Split::Failed(_), Some(_)) => self.counters.lost.bump(),
            _ => {}
        }
    }

    fn count(self, split: Split) {
        let counters = self.counters;
        match split {
            Split::Answered { parts } => {
                counters.solved.bump();
                counters.parts.add(parts as u64);
            }
            Split::OnePart => counters.one_part.bump(),
            Split::CrossingDependency => counters.crossing.bump(),
            Split::Failed(_) => counters.failed.bump(),
        }
    }
}

#[cfg(test)]
mod tests;
