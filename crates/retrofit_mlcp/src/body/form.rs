//! The J-form's A in body space: `A = K W~ K^T + cfm I`.
//!
//! Every row side on a body becomes K = Q^T j in that body's basis ([`basis`](super::basis)), and A x is formed per
//! body: t = the sum of K x over the body's rows, s = W~ t, and `(A x)_i = cfm x_i + K_i . s` over the row's sides.
//! A side with no body, or on a body that does not move, is left out. The form also keeps what the body factor
//! reads: each body's M~ = W~^-1 and the filled [`Pattern`] of the rows the problem can put in the set.

use std::error::Error;
use std::fmt;

use super::basis::{self, BasisError};
use super::mat6::{Mat6, Vec6, ZERO, dot};
use super::pattern::{NONE, Pattern};
use crate::jform::{JForm, JROW, LANES};
use crate::matrix::Matrix;
use crate::problem::Problem;

/// One side of a row: its body, numbered among the bodies that move, and its K.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Side {
    pub(crate) body: u32,
    pub(crate) k: Vec6,
}

const NO_SIDE: Side = Side {
    body: NONE,
    k: [0.0; 6],
};

/// Why a J-form has no A in body space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyFormError {
    /// The J-form and the problem do not agree on n.
    SizeMismatch { form: usize, problem: usize },
    /// The cfm is not a positive finite number; the body-space solve divides by it.
    CfmNotPositive,
    /// Body `body`'s rows hold a value that is not finite.
    NonFinite { body: usize },
    /// Body `body`'s JinvM rows give it a mass matrix with a negative direction, so A is not J M^-1 J^T there.
    NotSemiDefinite { body: usize },
}

impl fmt::Display for BodyFormError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::SizeMismatch { form, problem } => {
                write!(f, "the J-form has {form} rows, the problem {problem}")
            }
            Self::CfmNotPositive => write!(f, "the cfm is not a positive finite number"),
            Self::NonFinite { body } => {
                write!(f, "the rows on body {body} hold a value that is not finite")
            }
            Self::NotSemiDefinite { body } => write!(
                f,
                "the JinvM rows on body {body} give it a mass matrix with a negative direction"
            ),
        }
    }
}

impl Error for BodyFormError {}

/// The J-form's A in body space. It is built in place and reused from call to call, so a warm build allocates
/// nothing; after a failed build it holds no matrix (n is 0).
#[derive(Debug, Default)]
pub(crate) struct BodyForm {
    n: usize,
    cfm: f64,
    side_count: Vec<u8>,
    sides: Vec<[Side; 2]>,
    diag: Vec<f64>,
    // Per moving body: W~, M~, and A x's t and s.
    w: Vec<Mat6>,
    m: Vec<Mat6>,
    t: Vec<Vec6>,
    s: Vec<Vec6>,
    pattern: Pattern,
    // Scratch for `build`. Per pool body, its number among the bodies the blocks name (numbered in pool
    // order); per named body, its pool body, its sums J^T J and G^T J, its number among the moving bodies and
    // its basis.
    named: Vec<u32>,
    pool_body: Vec<u32>,
    jtj: Vec<Mat6>,
    gtj: Vec<Mat6>,
    moving: Vec<u32>,
    q: Vec<Option<Mat6>>,
}

impl BodyForm {
    /// A from `form` and the cfm on its diagonal, with the pattern of the rows `problem` can put in the set: every
    /// row but those with an infinite b and no limit dependency, which stay pinned at a bound.
    pub(crate) fn build(
        &mut self,
        form: &JForm,
        problem: &Problem,
        cfm: f32,
    ) -> Result<(), BodyFormError> {
        self.n = 0;
        if form.n() != problem.n() {
            return Err(BodyFormError::SizeMismatch {
                form: form.n(),
                problem: problem.n(),
            });
        }
        if !(cfm.is_finite() && cfm > 0.0) {
            return Err(BodyFormError::CfmNotPositive);
        }
        self.number_bodies(form);
        self.sum_rows(form);
        self.find_bases()?;
        self.make_sides(form, cfm);
        let b = problem.b();
        self.pattern
            .build(self.w.len(), &self.sides, &self.side_count, |i| {
                problem.dependency(i).is_some() || !b[i].is_infinite()
            });
        self.cfm = f64::from(cfm);
        self.n = form.n();
        Ok(())
    }

    fn number_bodies(&mut self, form: &JForm) {
        self.named.clear();
        self.named.resize(form.bodies(), NONE);
        for block in form.blocks() {
            for body in [block.body_a, block.body_b] {
                if let Ok(body) = usize::try_from(body) {
                    self.named[body] = 0;
                }
            }
        }
        self.pool_body.clear();
        for (body, number) in self.named.iter_mut().enumerate() {
            if *number != NONE {
                *number = self.pool_body.len() as u32;
                self.pool_body.push(body as u32);
            }
        }
    }

    /// Each named body's J^T J and G^T J, its rows added in row order.
    fn sum_rows(&mut self, form: &JForm) {
        let count = self.pool_body.len();
        for sums in [&mut self.jtj, &mut self.gtj] {
            sums.clear();
            sums.resize(count, ZERO);
        }
        for (c, block) in form.blocks().iter().enumerate() {
            let (j, jinvm) = form.block_rows(c);
            let rows = block.rows as usize;
            for r in 0..rows {
                for (side, body) in [block.body_a, block.body_b].into_iter().enumerate() {
                    let Ok(body) = usize::try_from(body) else {
                        continue;
                    };
                    let at = (side * rows + r) * JROW;
                    let (jv, gv) = (lanes(&j[at..]), lanes(&jinvm[at..]));
                    let number = self.named[body] as usize;
                    let (jtj, gtj) = (&mut self.jtj[number], &mut self.gtj[number]);
                    for p in 0..6 {
                        for q in 0..6 {
                            jtj[p][q] += jv[p] * jv[q];
                            gtj[p][q] += gv[p] * jv[q];
                        }
                    }
                }
            }
        }
    }

    fn find_bases(&mut self) -> Result<(), BodyFormError> {
        self.moving.clear();
        self.w.clear();
        self.m.clear();
        self.q.clear();
        for (number, (jtj, gtj)) in self.jtj.iter().zip(&self.gtj).enumerate() {
            match basis::find(jtj, gtj) {
                Ok(Some(basis)) => {
                    self.moving.push(self.w.len() as u32);
                    self.w.push(basis.w);
                    self.m.push(basis.m);
                    self.q.push(basis.q);
                }
                Ok(None) => self.moving.push(NONE),
                Err(error) => {
                    let body = self.pool_body[number] as usize;
                    return Err(match error {
                        BasisError::NonFinite => BodyFormError::NonFinite { body },
                        BasisError::NotSemiDefinite => BodyFormError::NotSemiDefinite { body },
                    });
                }
            }
        }
        let moving = self.w.len();
        for v in [&mut self.t, &mut self.s] {
            v.clear();
            v.resize(moving, [0.0; 6]);
        }
        Ok(())
    }

    /// Each row's sides on moving bodies with their K, and A's diagonal.
    fn make_sides(&mut self, form: &JForm, cfm: f32) {
        let n = form.n();
        self.side_count.clear();
        self.side_count.resize(n, 0);
        self.sides.clear();
        self.sides.resize(n, [NO_SIDE; 2]);
        self.diag.clear();
        self.diag.resize(n, f64::from(cfm));
        for (c, block) in form.blocks().iter().enumerate() {
            let (j, _) = form.block_rows(c);
            let rows = block.rows as usize;
            for r in 0..rows {
                let i = block.row as usize + r;
                for (side, body) in [block.body_a, block.body_b].into_iter().enumerate() {
                    let Ok(body) = usize::try_from(body) else {
                        continue;
                    };
                    let moving = self.moving[self.named[body] as usize];
                    if moving == NONE {
                        continue;
                    }
                    let jv = lanes(&j[(side * rows + r) * JROW..]);
                    let k = match &self.q[moving as usize] {
                        None => jv,
                        Some(q) => std::array::from_fn(|c| dot(&q[c], &jv)),
                    };
                    let w = &self.w[moving as usize];
                    let wk: Vec6 = std::array::from_fn(|p| dot(&w[p], &k));
                    self.diag[i] += dot(&k, &wk);
                    self.sides[i][usize::from(self.side_count[i])] = Side { body: moving, k };
                    self.side_count[i] += 1;
                }
            }
        }
    }

    /// Row i's sides on moving bodies.
    pub(super) fn sides_of(&self, i: usize) -> &[Side] {
        &self.sides[i][..usize::from(self.side_count[i])]
    }

    /// Body `body`'s M~ = W~^-1.
    pub(super) fn mass(&self, body: usize) -> &Mat6 {
        &self.m[body]
    }

    pub(super) fn pattern(&self) -> &Pattern {
        &self.pattern
    }

    pub(super) fn cfm(&self) -> f64 {
        self.cfm
    }
}

/// The six value lanes of the J-form row that starts `row`, in f64.
fn lanes(row: &[f32]) -> Vec6 {
    LANES.map(|lane| f64::from(row[lane]))
}

impl Matrix for BodyForm {
    fn n(&self) -> usize {
        self.n
    }

    #[inline(always)]
    fn diagonal(&self, i: usize) -> f32 {
        self.diag[i] as f32
    }

    /// Fills each moving body's t = the sum of K x over its rows and s = W~ t; [`BodyForm::row_dot`] reads them.
    #[inline(always)]
    fn prepare(&mut self, x: &[f64]) {
        debug_assert_eq!(x.len(), self.n, "x has one value per row");
        self.t.fill([0.0; 6]);
        for (i, &x_i) in x.iter().enumerate() {
            if x_i == 0.0 {
                continue;
            }
            for side in &self.sides[i][..usize::from(self.side_count[i])] {
                for (t, k) in self.t[side.body as usize].iter_mut().zip(&side.k) {
                    *t += k * x_i;
                }
            }
        }
        for ((s, w), t) in self.s.iter_mut().zip(&self.w).zip(&self.t) {
            *s = std::array::from_fn(|r| dot(&w[r], t));
        }
    }

    /// `(A x)_i` for the x last given to [`BodyForm::prepare`]: only the cfm term reads `x[i]` here.
    #[inline(always)]
    fn row_dot(&self, i: usize, x: &[f64]) -> f64 {
        let mut sum = self.cfm * x[i];
        for side in self.sides_of(i) {
            sum += dot(&side.k, &self.s[side.body as usize]);
        }
        sum
    }
}

#[cfg(test)]
mod tests;
