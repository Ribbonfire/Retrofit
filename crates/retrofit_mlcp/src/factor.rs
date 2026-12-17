//! The Cholesky factor L of A over an ordered set of A's rows (`L L^T = A[S][S]`), kept up to date while rows
//! are appended and removed. L's lower triangle is row-major with a fixed stride, in f64 built from the f32 A.
//!
//! The arithmetic follows the reference solver operation for operation, so answers match it bit for bit: a
//! row-wise (Crout) sweep in blocks of 16 rows, 4-column tiles left of the diagonal finished by an AVX2 kernel
//! that skips the 4-column chunks of L holding only zeros, a scalar finish on the diagonal region, a
//! Givens-style rank-1 update for a removal, and forward and backward substitution.
//!
//! Every function the solve runs here is `#[target_feature(enable = "avx2,fma")]`, like the solve's entry point
//! (see `active_set` for why), so only code that has proven AVX2 and FMA can call it.

use std::ops::Range;

use crate::cpu::Avx2Fma;
use crate::kernels::{self, BlockInverse, Chunks};
use crate::matrix::Elements;

/// A pivot that is not a positive number: A is not positive definite on the factored rows.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NotPositive;

/// The factor's buffers do not fit in memory.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NoMemory;

/// Rows per block of the sweep: a block's rows stay in L1/L2 while every earlier row streams past them once.
const BLOCK: usize = 16;

#[derive(Debug)]
pub(crate) struct Factor {
    cpu: Avx2Fma,
    /// L's row stride, and the most rows the set can hold.
    capacity: usize,
    l: Vec<f64>,
    /// `1 / L[k][k]`, by position.
    inv: Vec<f64>,
    /// The set: A's row at each position.
    rows: Vec<usize>,
    /// A removal's working column.
    column: Vec<f64>,
    /// Per 4-column tile, the inverse of its diagonal 4 x 4 block of L; valid for the tiles below
    /// `inverses_valid` (a removal invalidates its tile and every later one).
    inverses: Vec<BlockInverse>,
    inverses_valid: usize,
    /// Per tile, the offsets k of the 4-column chunks left of it whose 4 x 4 block of L (the tile's rows,
    /// columns k..k + 4) holds a nonzero value: the only chunks whose products can change the sweep's sums.
    /// Valid with `inverses`.
    chunks: Vec<Chunks>,
    /// The same list for the diagonal region's rows, rebuilt at each use.
    diagonal_chunks: Chunks,
}

/// Into `out`, the offsets k < `end` (multiples of 4) where a row of `rows` holds a nonzero value in L's
/// columns k..k + 4.
#[target_feature(enable = "avx2,fma")]
fn nonzero_chunks(l: &[f64], stride: usize, rows: Range<usize>, end: usize, out: &mut Chunks) {
    out.clear();
    for k in (0..end).step_by(4) {
        if rows.clone().any(|r| {
            l[r * stride + k..r * stride + k + 4]
                .iter()
                .any(|&v| v != 0.0)
        }) {
            out.push(k);
        }
    }
}

fn positive_sqrt(s: f64) -> Result<f64, NotPositive> {
    if s > 0.0 {
        Ok(s.sqrt())
    } else {
        Err(NotPositive)
    }
}

impl Factor {
    /// A factor for sets of up to `capacity` rows. Every buffer is allocated here, at full size, so the factor
    /// never allocates again. L and the chunk lists grow with `capacity` squared, so where they do not fit the
    /// factor is refused instead of aborting the process.
    pub(crate) fn new(cpu: Avx2Fma, capacity: usize) -> Result<Self, NoMemory> {
        let tiles = capacity.div_ceil(4);
        let values = capacity.checked_mul(capacity).ok_or(NoMemory)?;
        let mut l = Vec::new();
        l.try_reserve_exact(values).map_err(|_| NoMemory)?;
        l.resize(values, 0.0);
        let mut chunks = Vec::with_capacity(tiles);
        for _ in 0..tiles {
            chunks.push(Chunks::try_with_capacity(tiles).map_err(|_| NoMemory)?);
        }
        Ok(Self {
            cpu,
            capacity,
            l,
            inv: Vec::with_capacity(capacity),
            rows: Vec::with_capacity(capacity),
            column: vec![0.0; capacity],
            inverses: vec![[[0.0; 4]; 4]; tiles],
            inverses_valid: 0,
            chunks,
            diagonal_chunks: Chunks::try_with_capacity(tiles).map_err(|_| NoMemory)?,
        })
    }

    pub(crate) fn cpu(&self) -> Avx2Fma {
        self.cpu
    }

    pub(crate) fn capacity(&self) -> usize {
        self.capacity
    }

    /// A's row at each position of the set.
    pub(crate) fn rows(&self) -> &[usize] {
        &self.rows
    }

    fn at(&self, i: usize, j: usize) -> f64 {
        self.l[i * self.capacity + j]
    }

    /// Factors A over `rows` from scratch.
    #[target_feature(enable = "avx2,fma")]
    pub(crate) fn factor(&mut self, a: &impl Elements, rows: &[usize]) -> Result<(), NotPositive> {
        self.rows.clear();
        self.inv.clear();
        self.inverses_valid = 0;
        self.extend(a, rows)
    }

    /// The columns of the inverse of the diagonal 4 x 4 block at rows and columns j0..j0 + 4: column k solves
    /// `D x = e_k` by forward substitution.
    #[target_feature(enable = "avx2,fma")]
    fn block_inverse(&self, j0: usize) -> BlockInverse {
        let mut inverse = [[0.0; 4]; 4];
        for (k, x) in inverse.iter_mut().enumerate() {
            x[k] = self.inv[j0 + k];
            for c in k + 1..4 {
                let s: f64 = (k..c).map(|d| self.at(j0 + c, j0 + d) * x[d]).sum();
                x[c] = -s * self.inv[j0 + c];
            }
        }
        inverse
    }

    /// Appends A's rows `new_rows` to the set: the sweep, continued over the new rows.
    #[target_feature(enable = "avx2,fma")]
    pub(crate) fn extend(
        &mut self,
        a: &impl Elements,
        new_rows: &[usize],
    ) -> Result<(), NotPositive> {
        let from = self.rows.len();
        assert!(
            from + new_rows.len() <= self.capacity,
            "the set grows past the factor's capacity"
        );
        self.rows.extend_from_slice(new_rows);
        let m = self.rows.len();
        let stride = self.capacity;
        self.inv.resize(m, 0.0);
        for i in from..m {
            let row = &mut self.l[i * stride..i * stride + i + 1];
            a.gather(self.rows[i], &self.rows[..=i], row);
        }
        for i0 in (from..m).step_by(BLOCK) {
            let height = (m - i0).min(BLOCK);
            // Tiles whose four columns are rows finished before this block take the vector kernel; the
            // diagonal region after them takes the scalar finish.
            let diagonal_start = i0 & !3;
            for j0 in (0..diagonal_start).step_by(4) {
                let tile = j0 / 4;
                while self.inverses_valid <= tile {
                    let t = self.inverses_valid;
                    self.inverses[t] = self.block_inverse(4 * t);
                    nonzero_chunks(
                        &self.l,
                        stride,
                        4 * t..4 * t + 4,
                        4 * t,
                        &mut self.chunks[t],
                    );
                    self.inverses_valid += 1;
                }
                kernels::finish_tile(
                    self.cpu,
                    &mut self.l,
                    stride,
                    i0..i0 + height,
                    j0,
                    &self.chunks[tile],
                    &self.inverses[tile],
                );
            }
            for j0 in (diagonal_start..i0 + height).step_by(4) {
                self.finish_diagonal(i0, height, j0)?;
            }
        }
        Ok(())
    }

    /// The block's columns j0..j0 + 4 inside the diagonal region: the part left of j0 by the vector kernel,
    /// then the rest row by row.
    #[target_feature(enable = "avx2,fma")]
    fn finish_diagonal(&mut self, i0: usize, height: usize, j0: usize) -> Result<(), NotPositive> {
        let stride = self.capacity;
        let width = (i0 + height - j0).min(4);
        let mut prefix = [[0.0f64; 4]; BLOCK];
        if j0 > 0 {
            nonzero_chunks(
                &self.l,
                stride,
                j0..j0 + width,
                j0,
                &mut self.diagonal_chunks,
            );
            let b_rows = [0, 1, 2, 3].map(|c: usize| j0 + c.min(width - 1));
            let mut r = j0.saturating_sub(i0) & !1;
            while r < height {
                let a_rows = [i0 + r, i0 + (r + 1).min(height - 1)];
                let part = kernels::dot2x4(
                    self.cpu,
                    &self.l,
                    stride,
                    a_rows,
                    b_rows,
                    &self.diagonal_chunks,
                );
                prefix[r] = part[0];
                if r + 1 < height {
                    prefix[r + 1] = part[1];
                }
                r += 2;
            }
        }
        for (c, j) in (j0..j0 + width).enumerate() {
            let first = j.saturating_sub(i0);
            for (r, partial) in prefix.iter().enumerate().take(height).skip(first) {
                let i = i0 + r;
                let mut s = self.at(i, j) - partial[c];
                for k in j0..j {
                    s -= self.at(i, k) * self.at(j, k);
                }
                if i == j {
                    let d = positive_sqrt(s)?;
                    self.l[i * stride + i] = d;
                    self.inv[i] = 1.0 / d;
                } else {
                    self.l[i * stride + j] = s * self.inv[j];
                }
            }
        }
        Ok(())
    }

    /// Removes the row at `position`: a rank-1 update of the trailing block with the removed column, then the
    /// row and the column are squeezed out.
    #[target_feature(enable = "avx2,fma")]
    pub(crate) fn remove(&mut self, position: usize) {
        let m = self.rows.len();
        let stride = self.capacity;
        let p = position;
        let t = m - p - 1;
        for k in 0..t {
            self.column[k] = self.at(p + 1 + k, p);
        }
        for k in 0..t {
            let kk = p + 1 + k;
            let diag = self.at(kk, kk);
            let vk = self.column[k];
            let r = diag.hypot(vk);
            let inv_c = diag / r;
            let s = vk / diag;
            let c = r / diag;
            self.l[kk * stride + kk] = r;
            self.inv[kk] = 1.0 / r;
            for i in k + 1..t {
                let at = (p + 1 + i) * stride + kk;
                let updated = (self.l[at] + s * self.column[i]) * inv_c;
                self.l[at] = updated;
                self.column[i] = c * self.column[i] - s * updated;
            }
        }
        for i in p + 1..m {
            let (src, dst) = (i * stride, (i - 1) * stride);
            self.l.copy_within(src..src + p, dst);
            self.l.copy_within(src + p + 1..src + i + 1, dst + p);
        }
        self.rows.remove(p);
        self.inv.remove(p);
        self.inverses_valid = self.inverses_valid.min(p / 4);
    }

    /// Solves `L L^T y = rhs` in place; `rhs` is indexed by position in the set.
    #[target_feature(enable = "avx2,fma")]
    pub(crate) fn substitute(&self, rhs: &mut [f64]) {
        let m = self.rows.len();
        let stride = self.capacity;
        for k in 0..m {
            let row = &self.l[k * stride..k * stride + k];
            rhs[k] = (rhs[k] - kernels::dot(self.cpu, row, &rhs[..k])) * self.inv[k];
        }
        for k in (0..m).rev() {
            let z = rhs[k] * self.inv[k];
            rhs[k] = z;
            for (y, &lkj) in rhs[..k].iter_mut().zip(&self.l[k * stride..k * stride + k]) {
                *y -= lkj * z;
            }
        }
    }
}

#[cfg(test)]
mod tests;
