//! A as the game leaves it: n x n, row-major, f32, read in place.

use std::error::Error;
use std::fmt;

use crate::cpu::Avx2Fma;
use crate::kernels;
use crate::matrix::{Elements, Matrix};

/// The game's dense A, read in place. The solve reads only what it needs, so A must be the symmetric matrix
/// the game formed; nothing here checks the upper triangle against the lower one.
#[derive(Clone, Copy, Debug)]
pub struct Dense<'a> {
    cpu: Avx2Fma,
    n: usize,
    a: &'a [f32],
}

/// A dense buffer whose length is not n * n.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DenseSizeError {
    pub n: usize,
    pub len: usize,
}

impl fmt::Display for DenseSizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "a {n} x {n} matrix needs {} floats, the buffer holds {}",
            self.n.saturating_mul(self.n),
            self.len,
            n = self.n
        )
    }
}

impl Error for DenseSizeError {}

impl<'a> Dense<'a> {
    /// `a` holds the n x n matrix row by row: exactly n * n floats.
    pub fn new(cpu: Avx2Fma, n: usize, a: &'a [f32]) -> Result<Self, DenseSizeError> {
        if n.checked_mul(n) != Some(a.len()) {
            return Err(DenseSizeError { n, len: a.len() });
        }
        Ok(Self { cpu, n, a })
    }

    fn row(&self, i: usize) -> &'a [f32] {
        &self.a[i * self.n..(i + 1) * self.n]
    }
}

impl Matrix for Dense<'_> {
    fn n(&self) -> usize {
        self.n
    }

    #[inline(always)]
    fn diagonal(&self, i: usize) -> f32 {
        self.a[i * self.n + i]
    }

    #[inline(always)]
    fn prepare(&mut self, _x: &[f64]) {}

    #[inline(always)]
    fn row_dot(&self, i: usize, x: &[f64]) -> f64 {
        kernels::dot_mixed(self.cpu, self.row(i), x)
    }
}

impl Elements for Dense<'_> {
    #[inline(always)]
    fn gather(&self, i: usize, cols: &[usize], out: &mut [f64]) {
        debug_assert_eq!(cols.len(), out.len(), "one output per column");
        let row = self.row(i);
        for (o, &col) in out.iter_mut().zip(cols) {
            *o = f64::from(row[col]);
        }
    }

    #[inline(always)]
    fn subtract_row(&self, i: usize, cols: &[usize], x_i: f64, rhs: &mut [f64]) {
        debug_assert_eq!(cols.len(), rhs.len(), "one value per column");
        let row = self.row(i);
        for (r, &col) in rhs.iter_mut().zip(cols) {
            *r -= f64::from(row[col]) * x_i;
        }
    }
}
