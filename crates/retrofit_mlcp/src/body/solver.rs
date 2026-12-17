//! The body-space solve of one call: the J-form's A in body space and the active-set rules over the body factor.

use std::error::Error;
use std::fmt;

use super::factor::BodyFactor;
use super::form::{BodyForm, BodyFormError};
use crate::active_set::{ActiveSet, START_CAPACITY, SolveError, check_sizes};
use crate::cpu::Avx2Fma;
use crate::jform::JForm;
use crate::matrix::Matrix;
use crate::problem::Problem;

/// Why the body-space solve gave no answer. The answer buffer is left as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodySolveError {
    /// The J-form has no A in body space.
    Form(BodyFormError),
    /// The active set gave no answer.
    Solve(SolveError),
}

impl fmt::Display for BodySolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Form(error) => write!(f, "no A in body space: {error}"),
            Self::Solve(error) => write!(f, "the body-space solve failed: {error}"),
        }
    }
}

impl Error for BodySolveError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Form(error) => Some(error),
            Self::Solve(error) => Some(error),
        }
    }
}

impl From<BodyFormError> for BodySolveError {
    fn from(error: BodyFormError) -> Self {
        Self::Form(error)
    }
}

impl From<SolveError> for BodySolveError {
    fn from(error: SolveError) -> Self {
        Self::Solve(error)
    }
}

/// Iterations per stage before the body-space solve gives up. An iteration costs 0.12-0.35 ms at n 3800-5300, and
/// the islands of a mass explosion need 106-451 of them: once a set repeats, the stage flips one row per iteration
/// and the last 10-30 wrong rows take that long. The dense solver's limit of 100 would cut that tail and hand each
/// such call to the game's Dantzig solver, a step of 9-79 s.
const BODY_ITERATIONS: usize = 1000;

/// The body-space solver and every buffer it works in. The buffers keep what they grew to, so allocation stops once
/// the solver has seen its largest problem and, for each body index, the most bodies that index has shared a row
/// with.
#[derive(Debug)]
pub struct BodySolver {
    cpu: Avx2Fma,
    form: BodyForm,
    factor: BodyFactor,
    rules: ActiveSet,
}

impl BodySolver {
    pub fn new(cpu: Avx2Fma) -> Self {
        Self {
            cpu,
            form: BodyForm::default(),
            factor: BodyFactor::default(),
            rules: ActiveSet::with_capacity(START_CAPACITY, BODY_ITERATIONS),
        }
    }

    /// Active-set iterations the last solve ran, over both stages.
    #[cfg(test)]
    pub fn iterations(&self) -> u32 {
        self.rules.iterations()
    }

    /// The bounds of the last solve's stage 2: each friction row's set from its normal row's answer, every
    /// other row's as given. Meaningful after a successful solve.
    pub fn stage2_bounds(&self) -> (&[f64], &[f64]) {
        self.rules.stage2_bounds()
    }

    /// Solves `problem` with A = the J-form's J M^-1 J^T plus `cfm` on the diagonal, in body space, into `answer`
    /// (n values), which is written only on success.
    pub fn solve(
        &mut self,
        form: &JForm,
        problem: &Problem,
        cfm: f32,
        answer: &mut [f32],
    ) -> Result<(), BodySolveError> {
        self.rules.clear_iterations();
        self.form.build(form, problem, cfm)?;
        check_sizes(self.form.n(), problem.n(), answer.len())?;
        // As in the dense solver: `run` can return with the upper YMM halves in use, a panic included.
        let _clear = self.cpu.clear_upper_ymm_on_drop();
        // SAFETY: `run` requires AVX2 and FMA, and `self.cpu` proves this CPU has both.
        let solved = unsafe {
            self.rules
                .run(&mut self.factor, &mut self.form, problem, answer)
        };
        solved.map_err(BodySolveError::Solve)
    }
}

#[cfg(test)]
mod tests;
