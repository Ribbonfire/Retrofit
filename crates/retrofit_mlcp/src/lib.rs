//! The exact MLCP solve Retrofit puts in place of Scrap Mechanic's `btDantzigSolver::solveMLCP`, and the
//! math on the J-form behind the game's dense A.
//!
//! Callers hand in slices. Nothing here knows the game's memory layout or Windows; what it does know is
//! the game's own arithmetic (the order createMLCPFast adds A's terms in, and its diagonal constant),
//! because answers and rebuilt matrices have to match the game's bit for bit.
//!
//! The crate is built for baseline x86-64. The solver's kernels need AVX2 and FMA, so a [`Solver`] is made
//! from an [`Avx2Fma`], which only a CPU with both features hands out.

mod active_set;
mod agreement;
mod body;
mod cpu;
mod dense;
mod factor;
mod jform;
mod kernels;
mod matrix;
mod parts;
mod problem;
#[cfg(test)]
mod test_support;

pub use active_set::{SolveError, Solver};
pub use agreement::Agreement;
pub use body::{BodyFormError, BodySolveError, BodySolver};
pub use cpu::Avx2Fma;
pub use dense::{Dense, DenseSizeError};
pub use jform::{Block, GAME_CFM, JForm, JFormError, JMatrix, JROW, JScratch};
pub use matrix::{Elements, Matrix};
pub use parts::{Parts, Split};
pub use problem::{Problem, ProblemError};
