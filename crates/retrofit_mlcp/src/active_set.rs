//! The exact two-stage solve of the game's box LCP.
//!
//! Stage 1 solves the rows without a limit dependency, with every friction row off (x = 0). Stage 2 sets each
//! friction row's bounds to `-|hi x_normal|..|hi x_normal|` from stage 1's answer and solves all rows. Each
//! stage runs primal-dual active-set iterations from a start set guessed per row (`x = clip(b / A_ii)`); a
//! set seen before switches the stage to flipping one row per iteration, which cannot cycle.
//!
//! The rules are written once, over any [`SetFactor`]: the dense factor of A's set rows here ([`Solver`]) and the
//! body-space factor (`BodySolver`). Each solves the set's systems its own way; the steps around them are the same.
//!
//! The crate is built for baseline x86-64, yet the dense solve runs entirely as AVX2 code: `run` and every step
//! under it, here and in `factor`, carry `#[target_feature(enable = "avx2,fma")]`, and the compiler still decides
//! what to inline. On 192 captured J problems, steps left as baseline code cost 6 % of the solve's time, and steps
//! forced into `run` with `#[inline(always)]` cost 3 % (one huge function compiles worse). The arithmetic is the
//! same either way: Rust never fuses or reorders float operations.

use std::error::Error;
use std::fmt;

use crate::cpu::Avx2Fma;
use crate::factor::{Factor, NoMemory, NotPositive};
use crate::matrix::{Elements, Matrix};
use crate::problem::Problem;

/// Iterations per stage before the dense solver gives up. Each one refactors on A's elements, 12-87 ms at the
/// n of 3000-5300 a mass explosion brings, so a longer stage only stretches a stall.
const DENSE_ITERATIONS: usize = 100;
/// A bound at or past f32::MAX counts as no bound.
pub(crate) const UNBOUNDED: f64 = f32::MAX as f64;
/// The capacity a new solver starts with, above the largest problem seen in play.
pub(crate) const START_CAPACITY: usize = 768;
/// Grow in steps so a run of slightly larger problems does not reallocate every time.
const GROWTH_STEP: usize = 64;

/// Where a row stands in the current active set. The values are hashed to detect a repeated set; they match
/// the reference solver's, so a hash collision falls the same way in both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum RowState {
    /// Free: x from the factored system, w = 0.
    Inside = 0,
    AtLo = 1,
    AtHi = 2,
    /// Fixed for the whole stage: an infinite b, or a friction row whose normal pushes nothing.
    Pinned = 3,
    /// Not part of this stage: a friction row in stage 1.
    Off = 4,
}

/// Why a solve gave no answer. The answer buffer is left as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolveError {
    /// A pivot of the factor was not positive: A is not positive definite on the rows being solved.
    NotPositive,
    /// A stage did not settle within its iteration budget.
    NoConvergence,
    /// The answer holds a value that is not a finite f32.
    NonFinite,
    /// The buffers for a problem of n rows do not fit in memory; the solver keeps its old ones.
    NoMemory { n: usize },
    /// The matrix, the problem and the answer buffer do not agree on n.
    SizeMismatch {
        matrix: usize,
        problem: usize,
        answer: usize,
    },
}

impl fmt::Display for SolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::NotPositive => {
                write!(f, "the matrix is not positive definite on the solved rows")
            }
            Self::NoConvergence => write!(f, "a stage gave no answer within its iteration budget"),
            Self::NonFinite => write!(f, "the answer is not finite in f32"),
            Self::NoMemory { n } => write!(f, "no memory for the buffers of a {n}-row solve"),
            Self::SizeMismatch {
                matrix,
                problem,
                answer,
            } => write!(
                f,
                "the matrix has {matrix} rows, the problem {problem}, the answer buffer {answer}"
            ),
        }
    }
}

impl Error for SolveError {}

impl From<NotPositive> for SolveError {
    fn from(_: NotPositive) -> Self {
        Self::NotPositive
    }
}

/// The matrix, the problem and the answer buffer agree on n.
pub(crate) fn check_sizes(matrix: usize, problem: usize, answer: usize) -> Result<(), SolveError> {
    if matrix == problem && answer == problem {
        Ok(())
    } else {
        Err(SolveError::SizeMismatch {
            matrix,
            problem,
            answer,
        })
    }
}

/// A factor of the active set's systems `A_SS x = r`, kept up to date while rows enter and leave the set.
pub(crate) trait SetFactor<M: Matrix> {
    /// A's row at each position of the set.
    fn rows(&self) -> &[usize];

    /// Factors the set `rows` from scratch.
    fn factor(&mut self, a: &M, rows: &[usize]) -> Result<(), NotPositive>;

    /// Removes the row at `position`. Removals in descending positions leave the other positions valid.
    fn remove(&mut self, position: usize);

    /// Appends `rows` to the set.
    fn extend(&mut self, a: &M, rows: &[usize]) -> Result<(), NotPositive>;

    /// x on the set's rows from `A_SS x_S = b_S - A_SF x_F`. On entry x is zero on the set's rows and
    /// `fixed_nonzero` lists the rows outside it where x is not; `rhs` holds at least one value per set row.
    fn solve_set(
        &mut self,
        a: &mut M,
        b: &[f64],
        x: &mut [f64],
        fixed_nonzero: &[usize],
        rhs: &mut [f64],
    );
}

/// The dense factor's methods are AVX2 functions. Each call here relies on the factor's own `Avx2Fma` proof, and
/// `#[inline(always)]` keeps it inside the rules' AVX2 code.
impl<M: Elements> SetFactor<M> for Factor {
    #[inline(always)]
    fn rows(&self) -> &[usize] {
        Factor::rows(self)
    }

    #[inline(always)]
    fn factor(&mut self, a: &M, rows: &[usize]) -> Result<(), NotPositive> {
        // SAFETY: the factor's `Avx2Fma` proves the CPU has AVX2 and FMA.
        unsafe { Factor::factor(self, a, rows) }
    }

    #[inline(always)]
    fn remove(&mut self, position: usize) {
        // SAFETY: as in `factor`.
        unsafe { Factor::remove(self, position) }
    }

    #[inline(always)]
    fn extend(&mut self, a: &M, rows: &[usize]) -> Result<(), NotPositive> {
        // SAFETY: as in `factor`.
        unsafe { Factor::extend(self, a, rows) }
    }

    /// Only fixed rows with x != 0 add to the right-hand side; A's symmetry lets each be read as a row.
    #[inline(always)]
    fn solve_set(
        &mut self,
        a: &mut M,
        b: &[f64],
        x: &mut [f64],
        fixed_nonzero: &[usize],
        rhs: &mut [f64],
    ) {
        let rows = Factor::rows(self);
        let m = rows.len();
        for (pos, &row) in rows.iter().enumerate() {
            rhs[pos] = b[row];
        }
        for &j in fixed_nonzero {
            a.subtract_row(j, rows, x[j], &mut rhs[..m]);
        }
        // SAFETY: as in `factor`.
        unsafe { Factor::substitute(self, &mut rhs[..m]) };
        for (pos, &row) in Factor::rows(self).iter().enumerate() {
            x[row] = rhs[pos];
        }
    }
}

/// FNV-1a over the state bytes: the key of an active set.
#[target_feature(enable = "avx2,fma")]
fn set_key(state: &[RowState]) -> u64 {
    state.iter().fold(0xcbf2_9ce4_8422_2325, |h, &s| {
        (h ^ u64::from(s as u8)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The active-set rules and every buffer they work in, over any set factor. Once they have seen the largest
/// problem they will get, a solve allocates nothing.
#[derive(Debug)]
pub(crate) struct ActiveSet {
    state: Vec<RowState>,
    next: Vec<RowState>,
    x: Vec<f64>,
    w: Vec<f64>,
    b: Vec<f64>,
    lo: Vec<f64>,
    hi: Vec<f64>,
    inv_diag: Vec<f64>,
    tol: Vec<f64>,
    rhs: Vec<f64>,
    inside: Vec<usize>,
    fixed_nonzero: Vec<usize>,
    entering: Vec<usize>,
    leaving: Vec<usize>,
    seen: Vec<u64>,
    iterations: u32,
    max_iterations: usize,
}

impl ActiveSet {
    /// Room for problems of `capacity` rows, and `max_iterations` per stage before a solve gives up.
    pub(crate) fn with_capacity(capacity: usize, max_iterations: usize) -> Self {
        Self {
            state: Vec::with_capacity(capacity),
            next: Vec::with_capacity(capacity),
            x: Vec::with_capacity(capacity),
            w: Vec::with_capacity(capacity),
            b: Vec::with_capacity(capacity),
            lo: Vec::with_capacity(capacity),
            hi: Vec::with_capacity(capacity),
            inv_diag: Vec::with_capacity(capacity),
            tol: Vec::with_capacity(capacity),
            rhs: Vec::with_capacity(capacity),
            inside: Vec::with_capacity(capacity),
            fixed_nonzero: Vec::with_capacity(capacity),
            entering: Vec::with_capacity(capacity),
            leaving: Vec::with_capacity(capacity),
            seen: Vec::with_capacity(max_iterations),
            iterations: 0,
            max_iterations,
        }
    }

    /// Active-set iterations the last solve ran, over both stages.
    pub(crate) fn iterations(&self) -> u32 {
        self.iterations
    }

    /// Starts a solve's count of iterations.
    pub(crate) fn clear_iterations(&mut self) {
        self.iterations = 0;
    }

    /// The bounds of the last solve's stage 2: each friction row's set from its normal row's answer, every
    /// other row's as given. Meaningful after a successful solve.
    pub(crate) fn stage2_bounds(&self) -> (&[f64], &[f64]) {
        (&self.lo, &self.hi)
    }

    /// The two stages and the answer; sizes already checked.
    #[target_feature(enable = "avx2,fma")]
    pub(crate) fn run<M: Matrix, F: SetFactor<M>>(
        &mut self,
        factor: &mut F,
        a: &mut M,
        problem: &Problem,
        answer: &mut [f32],
    ) -> Result<(), SolveError> {
        let n = problem.n();
        self.set_up(a, problem);
        self.inside.clear();
        self.inside
            .extend((0..n).filter(|&i| self.state[i] == RowState::Inside));
        factor.factor(a, &self.inside)?;
        self.run_stage(factor, a)?;

        self.entering.clear();
        for i in 0..n {
            let Some(normal) = problem.dependency(i) else {
                continue;
            };
            let scale = (self.hi[i] * self.x[normal]).abs();
            self.lo[i] = -scale;
            self.hi[i] = scale;
            if scale == 0.0 {
                self.state[i] = RowState::Pinned;
                self.x[i] = 0.0;
            } else {
                self.state[i] = RowState::Inside;
                self.entering.push(i);
            }
        }
        factor.extend(a, &self.entering)?;
        self.run_stage(factor, a)?;

        if self.x.iter().any(|&x| !(x as f32).is_finite()) {
            return Err(SolveError::NonFinite);
        }
        for (out, &x) in answer.iter_mut().zip(&self.x) {
            *out = x as f32;
        }
        Ok(())
    }

    /// The per-row values both stages read, and stage 1's start set.
    #[target_feature(enable = "avx2,fma")]
    fn set_up(&mut self, a: &impl Matrix, problem: &Problem) {
        let n = problem.n();
        for v in [
            &mut self.x,
            &mut self.w,
            &mut self.b,
            &mut self.lo,
            &mut self.hi,
            &mut self.inv_diag,
            &mut self.tol,
            &mut self.rhs,
        ] {
            v.clear();
            v.resize(n, 0.0);
        }
        let (b, lo, hi) = (problem.b(), problem.lo(), problem.hi());
        for i in 0..n {
            let b_i = f64::from(b[i]);
            self.b[i] = b_i;
            self.lo[i] = f64::from(lo[i]);
            self.hi[i] = f64::from(hi[i]);
            self.inv_diag[i] = 1.0 / f64::from(a.diagonal(i));
            self.tol[i] = 1e-9 * (1.0 + if b_i.is_finite() { b_i.abs() } else { 0.0 });
        }
        self.state.clear();
        self.state.resize(n, RowState::Off);
        for i in 0..n {
            if problem.dependency(i).is_none() {
                self.state[i] = self.start_state(i);
            }
        }
    }

    #[target_feature(enable = "avx2,fma")]
    fn start_state(&mut self, i: usize) -> RowState {
        let b = self.b[i];
        if b.is_infinite() {
            self.x[i] = if b < 0.0 { self.lo[i] } else { self.hi[i] };
            return RowState::Pinned;
        }
        let (lo, hi) = (self.lo[i], self.hi[i]);
        if lo <= -UNBOUNDED && hi >= UNBOUNDED {
            return RowState::Inside;
        }
        let guess = b * self.inv_diag[i];
        if guess <= lo {
            RowState::AtLo
        } else if guess >= hi {
            RowState::AtHi
        } else {
            RowState::Inside
        }
    }

    /// x on the fixed rows from their state, x on the inside rows from `A_II x_I = b_I - A_IF x_F`.
    #[target_feature(enable = "avx2,fma")]
    fn compute_x<M: Matrix, F: SetFactor<M>>(&mut self, factor: &mut F, a: &mut M) {
        self.fixed_nonzero.clear();
        for (i, &state) in self.state.iter().enumerate() {
            match state {
                RowState::AtLo => self.x[i] = self.lo[i],
                RowState::AtHi => self.x[i] = self.hi[i],
                RowState::Inside | RowState::Off => self.x[i] = 0.0,
                RowState::Pinned => {}
            }
            if state != RowState::Inside && self.x[i] != 0.0 {
                self.fixed_nonzero.push(i);
            }
        }
        factor.solve_set(a, &self.b, &mut self.x, &self.fixed_nonzero, &mut self.rhs);
    }

    /// The first row whose state the current x and w contradict, with w filled for the rows at a bound.
    #[target_feature(enable = "avx2,fma")]
    fn first_violation(&mut self, a: &impl Matrix) -> Option<usize> {
        let mut first_bad = None;
        for i in 0..self.x.len() {
            let bad = match self.state[i] {
                RowState::Inside => {
                    self.x[i] < self.lo[i] - self.tol[i] || self.x[i] > self.hi[i] + self.tol[i]
                }
                state @ (RowState::AtLo | RowState::AtHi) => {
                    let w = a.row_dot(i, &self.x) - self.b[i];
                    self.w[i] = w;
                    if state == RowState::AtLo {
                        w < -self.tol[i]
                    } else {
                        w > self.tol[i]
                    }
                }
                RowState::Pinned | RowState::Off => false,
            };
            if bad && first_bad.is_none() {
                first_bad = Some(i);
            }
        }
        first_bad
    }

    /// The next set into `next`: every free row moved to where its predicted value lies, or, once a set has
    /// repeated, only `first_bad` flipped.
    #[target_feature(enable = "avx2,fma")]
    fn choose_next(&mut self, first_bad: usize, fallback: bool) {
        self.next.clear();
        self.next.extend_from_slice(&self.state);
        if fallback {
            let i = first_bad;
            self.next[i] = match self.state[i] {
                RowState::Inside if self.x[i] < self.lo[i] => RowState::AtLo,
                RowState::Inside => RowState::AtHi,
                _ => RowState::Inside,
            };
            return;
        }
        for (i, &state) in self.state.iter().enumerate() {
            if matches!(state, RowState::Pinned | RowState::Off) {
                continue;
            }
            let y = if state == RowState::Inside {
                self.x[i]
            } else {
                self.x[i] - self.w[i] * self.inv_diag[i]
            };
            self.next[i] = if y < self.lo[i] {
                RowState::AtLo
            } else if y > self.hi[i] {
                RowState::AtHi
            } else {
                RowState::Inside
            };
        }
    }

    #[target_feature(enable = "avx2,fma")]
    fn run_stage<M: Matrix, F: SetFactor<M>>(
        &mut self,
        factor: &mut F,
        a: &mut M,
    ) -> Result<(), SolveError> {
        self.seen.clear();
        let mut fallback = false;
        for _ in 0..self.max_iterations {
            self.compute_x(factor, a);
            a.prepare(&self.x);
            let Some(first_bad) = self.first_violation(a) else {
                return Ok(());
            };
            let key = set_key(&self.state);
            if self.seen.contains(&key) {
                fallback = true;
            }
            self.seen.push(key);
            self.choose_next(first_bad, fallback);

            self.leaving.clear();
            for (pos, &row) in factor.rows().iter().enumerate().rev() {
                if self.next[row] != RowState::Inside {
                    self.leaving.push(pos);
                }
            }
            for &pos in &self.leaving {
                factor.remove(pos);
            }
            self.entering.clear();
            self.entering.extend((0..self.x.len()).filter(|&i| {
                self.next[i] == RowState::Inside && self.state[i] != RowState::Inside
            }));
            factor.extend(a, &self.entering)?;
            std::mem::swap(&mut self.state, &mut self.next);
            self.iterations += 1;
        }
        Err(SolveError::NoConvergence)
    }
}

/// The solver of a matrix whose elements it can read (the dense or the J-form A): the rules over the dense
/// factor of A's set rows. Once it has seen the largest problem it will get, a solve allocates nothing.
#[derive(Debug)]
pub struct Solver {
    factor: Factor,
    rules: ActiveSet,
}

impl Solver {
    /// A solver with room for problems of 768 rows, above the largest seen in play. A larger problem grows it.
    ///
    /// # Panics
    /// If the 5 MB its buffers take do not fit in memory.
    pub fn new(cpu: Avx2Fma) -> Self {
        Self::with_capacity(cpu, START_CAPACITY)
            .expect("a 768-row solver's 5 MB of buffers fit in memory")
    }

    fn with_capacity(cpu: Avx2Fma, capacity: usize) -> Result<Self, NoMemory> {
        Ok(Self {
            factor: Factor::new(cpu, capacity)?,
            rules: ActiveSet::with_capacity(capacity, DENSE_ITERATIONS),
        })
    }

    /// The largest n this solver takes without allocating; a larger problem grows it first.
    fn capacity(&self) -> usize {
        self.factor.capacity()
    }

    /// Active-set iterations the last solve ran, over both stages.
    pub fn iterations(&self) -> u32 {
        self.rules.iterations()
    }

    /// The bounds of the last solve's stage 2: each friction row's set from its normal row's answer, every
    /// other row's as given. Meaningful after a successful solve.
    pub fn stage2_bounds(&self) -> (&[f64], &[f64]) {
        self.rules.stage2_bounds()
    }

    /// Solves `problem` with matrix `a` into `answer` (n values), which is written only on success.
    pub fn solve(
        &mut self,
        a: &mut impl Elements,
        problem: &Problem,
        answer: &mut [f32],
    ) -> Result<(), SolveError> {
        self.rules.clear_iterations();
        let n = problem.n();
        check_sizes(a.n(), n, answer.len())?;
        if n > self.capacity() {
            *self = Self::with_capacity(self.factor.cpu(), n.next_multiple_of(GROWTH_STEP))
                .map_err(|NoMemory| SolveError::NoMemory { n })?;
        }
        // The caller may be SSE code (the game is), and `run` can return with the upper YMM halves dirty, on a
        // panic too, after which the hook hands the call to the game's solver.
        let _clear = self.factor.cpu().clear_upper_ymm_on_drop();
        // SAFETY: `run` requires AVX2 and FMA, and the factor's `Avx2Fma` proves this CPU has both.
        unsafe { self.rules.run(&mut self.factor, a, problem, answer) }
    }
}

#[cfg(test)]
mod tests;
