//! The vectors of one solveMLCP call: b, the bounds and the limit dependencies.

use std::error::Error;
use std::fmt;

/// One box LCP besides its matrix: find x with `lo <= x <= hi` and `w = A x - b` such that every row is
/// inside its bounds with `w_i = 0`, at `lo_i` with `w_i >= 0`, or at `hi_i` with `w_i <= 0`.
///
/// A row with `dep[i] = k >= 0` is a friction row: its bounds are not its own but `-|hi_i x_k|..|hi_i x_k|`,
/// set from the normal row k's answer (Bullet's `findex`). A negative `dep[i]` means no dependency.
#[derive(Clone, Copy, Debug)]
pub struct Problem<'a> {
    b: &'a [f32],
    lo: &'a [f32],
    hi: &'a [f32],
    dep: &'a [i32],
}

/// Why a problem was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProblemError {
    /// The four vectors differ in length.
    LengthMismatch {
        b: usize,
        lo: usize,
        hi: usize,
        dep: usize,
    },
    /// A limit dependency names a row past the last one.
    BadDependency { row: usize, dependency: i32 },
}

impl fmt::Display for ProblemError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::LengthMismatch { b, lo, hi, dep } => write!(
                f,
                "b, lo, hi and dep hold {b}, {lo}, {hi} and {dep} values, not one length"
            ),
            Self::BadDependency { row, dependency } => {
                write!(
                    f,
                    "row {row} depends on row {dependency}, past the last row"
                )
            }
        }
    }
}

impl Error for ProblemError {}

impl<'a> Problem<'a> {
    /// A problem over the four vectors, which must share one length (the row count); every
    /// non-negative `dep[i]` must name a row.
    pub fn new(
        b: &'a [f32],
        lo: &'a [f32],
        hi: &'a [f32],
        dep: &'a [i32],
    ) -> Result<Self, ProblemError> {
        let n = b.len();
        if lo.len() != n || hi.len() != n || dep.len() != n {
            return Err(ProblemError::LengthMismatch {
                b: n,
                lo: lo.len(),
                hi: hi.len(),
                dep: dep.len(),
            });
        }
        let bad = dep
            .iter()
            .position(|&d| usize::try_from(d).is_ok_and(|d| d >= n));
        if let Some(row) = bad {
            return Err(ProblemError::BadDependency {
                row,
                dependency: dep[row],
            });
        }
        Ok(Self { b, lo, hi, dep })
    }

    /// The number of rows.
    pub fn n(&self) -> usize {
        self.b.len()
    }

    pub fn b(&self) -> &'a [f32] {
        self.b
    }

    pub(crate) fn lo(&self) -> &'a [f32] {
        self.lo
    }

    pub(crate) fn hi(&self) -> &'a [f32] {
        self.hi
    }

    /// Row i's normal row, when it is a friction row.
    pub(crate) fn dependency(&self, i: usize) -> Option<usize> {
        usize::try_from(self.dep[i]).ok()
    }
}
