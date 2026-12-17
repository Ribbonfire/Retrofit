//! Each body's directions and its mass matrix in them.
//!
//! The rows on a body span d <= 6 of its six directions. The body form needs an orthonormal basis Q of them and
//! W~ = Q^T W Q, where W is the body's M^-1 as the J-form carries it: the JinvM rows are G = J W, so G^T J = W J^T J,
//! and W is known on the rows' span, which is all of it that A = J W J^T reads. There are two ways to a basis: the
//! identity where the Cholesky of J^T J keeps every squared pivot above `IDENTITY_FLOOR` of its largest diagonal, with
//! W = (G^T J)(J^T J)^-1 symmetrized, and cyclic Jacobi on J^T J for every other body.
//!
//! The factor inverts W~, so W~ has to be positive definite. A body that does not move has W = 0, and one with
//! locked directions a semi-definite W. For those, W~ is restricted to its range: its eigenvectors with an
//! eigenvalue above `EIGEN_FLOOR` of the largest become the basis, and a body left with none drops out, just like
//! a side with no body. A direction the rows do not span, or that W does not move, adds nothing to A, so both cuts
//! are exact for it. A direction dropped at the floor carries at most that share: a J^T J eigenvalue is the sum of
//! the rows' squares along its direction, so each row's component there is at most 1e-5 of the square root of the
//! largest, and a W~ direction adds at most 1e-10 of W~'s largest eigenvalue to A.

use super::mat6::{self, Mat6, Vec6, ZERO, dot};

/// The share of the largest eigenvalue (or diagonal) at or under which a direction counts as absent.
const EIGEN_FLOOR: f64 = 1e-10;

/// The share of J^T J's largest diagonal every Cholesky pivot has to stay above for the identity path; under it the
/// eigen path takes the body. Stricter than `EIGEN_FLOOR` because a pivot is not an eigenvalue: on a body whose rows
/// span five directions exactly, the Cholesky of J^T J leaves a last pivot of pure rounding, 1e-10 to 1e-8 of the
/// largest diagonal; W divided by it gets a large negative direction and the body is refused. 48 such bodies turned
/// up in sub-problems cut from captured game calls. Jacobi sees that direction's eigenvalue for the rounding it is,
/// near 1e-17 of the largest.
const IDENTITY_FLOOR: f64 = 1e-7;

/// A negative eigenvalue of W~ down to this share of the largest is rounding in the f32 rows. One further down
/// means the rows are not J M^-1 J^T's.
const NEGATIVE_FLOOR: f64 = 1e-6;

/// One body's basis, W~ and M~ = W~^-1, padded to six directions: basis rows past the body's own are zero, so
/// are the K columns they make, and W~ and M~ are the identity there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Basis {
    /// The basis vectors in the six lanes, as rows; `None` for the identity.
    pub(crate) q: Option<Mat6>,
    pub(crate) w: Mat6,
    pub(crate) m: Mat6,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BasisError {
    NonFinite,
    NotSemiDefinite,
}

/// A body's basis from the sums over its rows, `jtj` = J^T J and `gtj` = G^T J; `None` for a body that does not
/// move, where W moves none of the directions the rows span and the body adds nothing to A.
pub(crate) fn find(jtj: &Mat6, gtj: &Mat6) -> Result<Option<Basis>, BasisError> {
    if !jtj.iter().chain(gtj).flatten().all(|v| v.is_finite()) {
        return Err(BasisError::NonFinite);
    }
    // J^T J's diagonal holds sums of squares, so its largest is zero only when every J row on the body is.
    let largest = (0..6).map(|i| jtj[i][i]).fold(0.0, f64::max);
    if largest == 0.0 {
        return Ok(None);
    }
    match identity_w(jtj, gtj, largest) {
        Some(w) => positive(None, w, 6),
        None => {
            let (q, w, d) = eigen_basis(jtj, gtj);
            positive(Some(q), w, d)
        }
    }
}

/// W = (G^T J)(J^T J)^-1 symmetrized, when the Cholesky of J^T J keeps every squared pivot above `IDENTITY_FLOOR` of
/// its largest diagonal. Row c of W solves (J^T J) x = (row c of G^T J).
fn identity_w(jtj: &Mat6, gtj: &Mat6, largest: f64) -> Option<Mat6> {
    let mut l = *jtj;
    let mut inv = [0.0; 6];
    mat6::cholesky(&mut l, 6, &mut inv, IDENTITY_FLOOR * largest).ok()?;
    let mut x = ZERO;
    for (row, &g) in x.iter_mut().zip(gtj) {
        *row = g;
        mat6::forward(&l, &inv, 6, row);
        mat6::backward(&l, &inv, 6, row);
    }
    Some(std::array::from_fn(|a| {
        std::array::from_fn(|b| 0.5 * (x[a][b] + x[b][a]))
    }))
}

/// J^T J's eigenvectors above `EIGEN_FLOOR` of its largest eigenvalue as the basis (rows of the first), and W~ =
/// Q^T W Q from W Q = (G^T J) Q / lambda, symmetrized, in the leading d x d of the second.
fn eigen_basis(jtj: &Mat6, gtj: &Mat6) -> (Mat6, Mat6, usize) {
    let (values, vectors) = mat6::jacobi(*jtj);
    let largest = values.iter().copied().fold(0.0, f64::max);
    let mut q = ZERO;
    let mut lambda = [0.0; 6];
    let mut d = 0;
    for (e, &value) in values.iter().enumerate() {
        if value > EIGEN_FLOOR * largest {
            for (p, vector) in vectors.iter().enumerate() {
                q[d][p] = vector[e];
            }
            lambda[d] = value;
            d += 1;
        }
    }
    let mut wt = ZERO;
    for cb in 0..d {
        let gq: Vec6 = std::array::from_fn(|p| dot(&gtj[p], &q[cb]));
        for ca in 0..d {
            wt[ca][cb] = dot(&q[ca], &gq) / lambda[cb];
        }
    }
    let mut w = ZERO;
    for ca in 0..d {
        for cb in 0..d {
            w[ca][cb] = 0.5 * (wt[ca][cb] + wt[cb][ca]);
        }
    }
    (q, w, d)
}

/// The basis as it is when W~'s leading d x d is positive definite (its Cholesky keeps every squared pivot above
/// `EIGEN_FLOOR` of its largest diagonal), restricted to W~'s range otherwise.
fn positive(q: Option<Mat6>, w: Mat6, d: usize) -> Result<Option<Basis>, BasisError> {
    let largest = (0..d).map(|i| w[i][i]).fold(0.0, f64::max);
    let mut l = w;
    let mut inv = [0.0; 6];
    if largest > 0.0 && mat6::cholesky(&mut l, d, &mut inv, EIGEN_FLOOR * largest).is_ok() {
        return Ok(Some(padded(q, w, mat6::inverse(&l, &inv, d), d)));
    }
    range(q.as_ref(), w)
}

/// The basis of W~'s eigenvectors with an eigenvalue above `EIGEN_FLOOR` of the largest magnitude, W~ diagonal in
/// it. `w` is zero past its leading block, so Jacobi keeps those directions out.
fn range(q: Option<&Mat6>, w: Mat6) -> Result<Option<Basis>, BasisError> {
    let (values, vectors) = mat6::jacobi(w);
    let scale = values.iter().fold(0.0, |s: f64, v| s.max(v.abs()));
    if scale == 0.0 {
        return Ok(None);
    }
    if values.iter().any(|&v| v < -NEGATIVE_FLOOR * scale) {
        return Err(BasisError::NotSemiDefinite);
    }
    let mut basis = ZERO;
    let mut diagonal = ZERO;
    let mut inverse = ZERO;
    let mut r = 0;
    for (e, &value) in values.iter().enumerate() {
        if value > EIGEN_FLOOR * scale {
            // The eigenvector's coordinates are in Q's basis: sum them over Q's rows.
            for (p, out) in basis[r].iter_mut().enumerate() {
                *out = match q {
                    None => vectors[p][e],
                    Some(q) => (0..6).map(|k| vectors[k][e] * q[k][p]).sum(),
                };
            }
            diagonal[r][r] = value;
            inverse[r][r] = 1.0 / value;
            r += 1;
        }
    }
    Ok(Some(padded(Some(basis), diagonal, inverse, r)))
}

/// W~ and M~ with the identity past their leading d x d.
fn padded(q: Option<Mat6>, mut w: Mat6, mut m: Mat6, d: usize) -> Basis {
    for c in d..6 {
        w[c][c] = 1.0;
        m[c][c] = 1.0;
    }
    Basis { q, w, m }
}

#[cfg(test)]
mod tests;
