//! The 6 x 6 blocks of the body form and its factor: one body's six directions, three linear and three angular.
//! The functions work on the leading d x d of a block; the factor passes the constant 6, so its loops compile
//! for six.

use crate::factor::NotPositive;

pub(crate) type Mat6 = [[f64; 6]; 6];
pub(crate) type Vec6 = [f64; 6];

pub(crate) const ZERO: Mat6 = [[0.0; 6]; 6];

pub(crate) const IDENTITY: Mat6 = {
    let mut m = ZERO;
    let mut i = 0;
    while i < 6 {
        m[i][i] = 1.0;
        i += 1;
    }
    m
};

#[inline(always)]
pub(crate) fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// The lower Cholesky factor L of the leading d x d of symmetric `h`, in place; only the lower triangle is read
/// and written. `inv` gets 1 / L_jj. A squared pivot at or below `floor` (or NaN) is refused, and `h` is left
/// part-factored.
#[inline(always)]
pub(crate) fn cholesky(
    h: &mut Mat6,
    d: usize,
    inv: &mut Vec6,
    floor: f64,
) -> Result<(), NotPositive> {
    for j in 0..d {
        let s = h[j][j] - dot(&h[j][..j], &h[j][..j]);
        if s.is_nan() || s <= floor {
            return Err(NotPositive);
        }
        let l = s.sqrt();
        h[j][j] = l;
        inv[j] = 1.0 / l;
        for i in j + 1..d {
            let (upper, lower) = h.split_at_mut(i);
            lower[0][j] = (lower[0][j] - dot(&lower[0][..j], &upper[j][..j])) * inv[j];
        }
    }
    Ok(())
}

/// L y = b in place, for the leading d x d of a factor from [`cholesky`].
#[inline(always)]
pub(crate) fn forward(l: &Mat6, inv: &Vec6, d: usize, b: &mut Vec6) {
    for j in 0..d {
        b[j] = (b[j] - dot(&l[j][..j], &b[..j])) * inv[j];
    }
}

/// L^T x = y in place, for the leading d x d of a factor from [`cholesky`].
#[inline(always)]
pub(crate) fn backward(l: &Mat6, inv: &Vec6, d: usize, b: &mut Vec6) {
    for j in (0..d).rev() {
        let mut s = b[j];
        for i in j + 1..d {
            s -= l[i][j] * b[i];
        }
        b[j] = s * inv[j];
    }
}

/// The inverse of the leading d x d of the matrix whose factor [`cholesky`] left in `l` and `inv`; zero past it.
pub(crate) fn inverse(l: &Mat6, inv: &Vec6, d: usize) -> Mat6 {
    let mut m = ZERO;
    for e in 0..d {
        let mut column = [0.0; 6];
        column[e] = 1.0;
        forward(l, inv, d, &mut column);
        backward(l, inv, d, &mut column);
        for (row, &value) in m.iter_mut().zip(&column).take(d) {
            row[e] = value;
        }
    }
    m
}

/// The eigenvalues and eigenvectors (the columns of the second) of a symmetric matrix, by cyclic Jacobi: sweeps
/// of plane rotations until the off-diagonal sum of squares falls under 1e-30 of the total, at most 50. A pair
/// whose element is exactly zero is never rotated, so rows and columns that start zero keep out of the rest.
pub(crate) fn jacobi(mut a: Mat6) -> (Vec6, Mat6) {
    let mut v = IDENTITY;
    let norm: f64 = a.iter().flatten().map(|x| x * x).sum();
    for _ in 0..50 {
        let off: f64 = (0..6)
            .flat_map(|p| (0..6).filter(move |&q| q != p).map(move |q| (p, q)))
            .map(|(p, q)| a[p][q] * a[p][q])
            .sum();
        if off <= 1e-30 * norm {
            break;
        }
        for p in 0..6 {
            for q in p + 1..6 {
                if a[p][q] == 0.0 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for row in a.iter_mut() {
                    let (kp, kq) = (row[p], row[q]);
                    row[p] = c * kp - s * kq;
                    row[q] = s * kp + c * kq;
                }
                let (upper, lower) = a.split_at_mut(q);
                for (pk, qk) in upper[p].iter_mut().zip(lower[0].iter_mut()) {
                    let (vp, vq) = (*pk, *qk);
                    *pk = c * vp - s * vq;
                    *qk = s * vp + c * vq;
                }
                for row in v.iter_mut() {
                    let (kp, kq) = (row[p], row[q]);
                    row[p] = c * kp - s * kq;
                    row[q] = s * kp + c * kq;
                }
            }
        }
    }
    (std::array::from_fn(|i| a[i][i]), v)
}

#[cfg(test)]
mod tests;
