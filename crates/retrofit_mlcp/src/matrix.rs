//! The solve's view of A. Everything the active-set solve and the factor read from the matrix goes through
//! [`Matrix`] and [`Elements`], so A can be the game's dense array ([`Dense`](crate::Dense)), one built on demand
//! from the J-form ([`JMatrix`](crate::JMatrix)) or the J-form's A in body space (`BodyForm`, inside
//! [`BodySolver`](crate::BodySolver)).

/// A symmetric n x n matrix, as the active-set solve reads it: its diagonal and A x row by row.
///
/// The solve factors A over sets of its rows, so A must be positive definite on every such set; where it is
/// not, the solve reports [`SolveError::NotPositive`](crate::SolveError::NotPositive).
///
/// The methods the solve calls per row (all but [`Matrix::n`]) should be `#[inline(always)]`. The solve's
/// steps are AVX2 functions, and a trait method cannot be one: compiled on its own it is baseline code
/// (measured on [`JMatrix`](crate::JMatrix): 1.5 % of the solve's time).
pub trait Matrix {
    /// The row count.
    fn n(&self) -> usize;

    /// `A[i][i]`.
    fn diagonal(&self, i: usize) -> f32;

    /// Takes the x (n values) that the following [`Matrix::row_dot`] calls ask about.
    fn prepare(&mut self, x: &[f64]);

    /// `(A x)_i` in f64, for the x last given to [`Matrix::prepare`].
    fn row_dot(&self, i: usize, x: &[f64]) -> f64;
}

/// A matrix whose elements can be read one by one, as the dense factor of the active set's systems reads them.
/// The same `#[inline(always)]` advice holds as for [`Matrix`].
pub trait Elements: Matrix {
    /// `out[k] = A[i][cols[k]]` for every k. `cols` and `out` have one length.
    fn gather(&self, i: usize, cols: &[usize], out: &mut [f64]);

    /// `rhs[k] -= A[i][cols[k]] * x_i` for every k. `cols` and `rhs` have one length.
    fn subtract_row(&self, i: usize, cols: &[usize], x_i: f64, rhs: &mut [f64]);
}
