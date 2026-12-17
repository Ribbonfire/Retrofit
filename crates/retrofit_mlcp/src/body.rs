//! The box LCP solved in body space.
//!
//! The game forms A = J M^-1 J^T + cfm I with M^-1 block-diagonal, one 6 x 6 block per body, so every row of A
//! is a sum over at most two bodies of six numbers each. The body form keeps A in that shape, per body in a basis
//! of the directions its rows span, and the body factor solves the active set's systems over bodies instead of
//! rows. [`BodySolver`] runs the crate's active-set rules over the two.

mod basis;
mod factor;
mod form;
mod mat6;
mod pattern;
mod solver;

pub use form::BodyFormError;
pub use solver::{BodySolveError, BodySolver};
