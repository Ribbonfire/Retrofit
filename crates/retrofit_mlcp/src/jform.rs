//! The J-form of one MLCP problem, and A exactly as the game's createMLCPFast forms it from that J-form.
//!
//! For every constraint row, createMLCPFast writes one 8-float row per body into J3 and JinvM3:
//! `[n.x, n.y, n.z, pad, (r x n).x, (r x n).y, (r x n).z, pad]`, and in JinvM3 the same row times the body's
//! inverse mass and inverse world inertia; a side with no body gets zero rows. A constraint is a block of
//! consecutive rows; its body A rows sit at `2 * row + r` and its body B rows at `2 * row + rows + r`. A
//! depends on these two arrays and the blocks alone, so a solve can work from them without ever forming the
//! n x n matrix.
//!
//! A block that names one body on both sides is refused. For such a block Bullet reads the B rows for both of
//! its joint-list entries, and its A is no longer J M^-1 J^T, which [`JMatrix::row_dot`] relies on.

use std::error::Error;
use std::fmt;

use crate::matrix::{Elements, Matrix};

/// Floats in one J3 / JinvM3 row. Lanes 3 and 7 are padding and never read.
pub const JROW: usize = 8;

/// The lanes of a row that hold values.
pub(crate) const LANES: [usize; 6] = [0, 1, 2, 4, 5, 6];

/// The constant the game's formation adds to A's diagonal: `m_globalCfm / m_timeStep` = 1e-5 / 0.025, one
/// f32 division in createMLCPFast. Captured matrices pin it only to 0x39d1b715..=0x39d1b718 (every value there
/// gives the same A); the division fixes 0x39d1b717. The reference answer hash `retrofit_gate` checks was taken
/// with 0x39d1b715, the lowest value that fits.
pub const GAME_CFM: f32 = f32::from_bits(0x39d1_b717);

type Row = [f32; JROW];

/// One constraint: `rows` rows starting at `row`, and its two solver bodies. A body is -1 where the game has
/// no original body behind it; the formation leaves that side out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Block {
    pub row: u32,
    pub rows: u32,
    pub body_a: i32,
    pub body_b: i32,
}

impl Block {
    fn start(self) -> usize {
        self.row as usize
    }

    fn count(self) -> usize {
        self.rows as usize
    }

    fn body(self, side: usize) -> Option<usize> {
        let body = if side == 0 { self.body_a } else { self.body_b };
        usize::try_from(body).ok()
    }
}

/// Why a J-form or a matrix buffer was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JFormError {
    NoRows,
    TooManyRows {
        n: usize,
    },
    RowsShort {
        needed: usize,
        j: usize,
        jinvm: usize,
    },
    BlockStart {
        block: usize,
        expected: usize,
        found: usize,
    },
    EmptyBlock {
        block: usize,
    },
    BlockOverrun {
        block: usize,
    },
    RowsUncovered {
        covered: usize,
        n: usize,
    },
    BadBody {
        block: usize,
        body: i32,
        bodies: usize,
    },
    SameBody {
        block: usize,
        body: i32,
    },
    MatrixSize {
        needed: usize,
        found: usize,
    },
}

impl fmt::Display for JFormError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::NoRows => write!(f, "the problem has no rows"),
            Self::TooManyRows { n } => write!(f, "{n} rows is more than a u32 counts"),
            Self::RowsShort { needed, j, jinvm } => {
                write!(f, "J3 / JinvM3 hold {j} / {jinvm} floats, {needed} needed")
            }
            Self::BlockStart {
                block,
                expected,
                found,
            } => write!(
                f,
                "block {block} starts at row {found}, expected {expected}"
            ),
            Self::EmptyBlock { block } => write!(f, "block {block} has no rows"),
            Self::BlockOverrun { block } => write!(f, "block {block} runs past the last row"),
            Self::RowsUncovered { covered, n } => {
                write!(f, "the blocks cover {covered} of {n} rows")
            }
            Self::BadBody {
                block,
                body,
                bodies,
            } => write!(f, "block {block} names body {body}, outside -1..{bodies}"),
            Self::SameBody { block, body } => {
                write!(f, "block {block} names body {body} on both sides")
            }
            Self::MatrixSize { needed, found } => {
                write!(f, "the matrix buffer holds {found} floats, {needed} needed")
            }
        }
    }
}

impl Error for JFormError {}

/// A checked view of one problem's J-form: every block in order, together covering rows `0..n`.
#[derive(Clone, Copy, Debug)]
pub struct JForm<'a> {
    n: usize,
    j: &'a [Row],
    jinvm: &'a [Row],
    blocks: &'a [Block],
    bodies: usize,
}

impl<'a> JForm<'a> {
    /// `j` and `jinvm` are J3 and JinvM3 (at least `2 n` rows of [`JROW`] floats each). `bodies` is the size
    /// of the solver-body pool the blocks' body ids index; the J-form math allocates per body, so an id at or
    /// above it is refused.
    pub fn new(
        n: usize,
        j: &'a [f32],
        jinvm: &'a [f32],
        blocks: &'a [Block],
        bodies: usize,
    ) -> Result<Self, JFormError> {
        if n == 0 {
            return Err(JFormError::NoRows);
        }
        // Bounding n by a u32 keeps every size below (2 n JROW, n * n) inside a 64-bit usize.
        if u32::try_from(n).is_err() {
            return Err(JFormError::TooManyRows { n });
        }
        let needed = 2 * n * JROW;
        if j.len() < needed || jinvm.len() < needed {
            return Err(JFormError::RowsShort {
                needed,
                j: j.len(),
                jinvm: jinvm.len(),
            });
        }
        let mut next = 0;
        for (c, block) in blocks.iter().enumerate() {
            if block.start() != next {
                return Err(JFormError::BlockStart {
                    block: c,
                    expected: next,
                    found: block.start(),
                });
            }
            if block.rows == 0 {
                return Err(JFormError::EmptyBlock { block: c });
            }
            next += block.count();
            if next > n {
                return Err(JFormError::BlockOverrun { block: c });
            }
            for body in [block.body_a, block.body_b] {
                if body < -1 || usize::try_from(body).is_ok_and(|b| b >= bodies) {
                    return Err(JFormError::BadBody {
                        block: c,
                        body,
                        bodies,
                    });
                }
            }
            if block.body_a >= 0 && block.body_a == block.body_b {
                return Err(JFormError::SameBody {
                    block: c,
                    body: block.body_a,
                });
            }
        }
        if next != n {
            return Err(JFormError::RowsUncovered { covered: next, n });
        }
        Ok(Self {
            n,
            j: j[..needed].as_chunks::<JROW>().0,
            jinvm: jinvm[..needed].as_chunks::<JROW>().0,
            blocks,
            bodies,
        })
    }

    /// The blocks, in row order.
    pub fn blocks(&self) -> &'a [Block] {
        self.blocks
    }

    pub(crate) fn n(&self) -> usize {
        self.n
    }

    /// The size of the body pool the blocks' body ids index.
    pub(crate) fn bodies(&self) -> usize {
        self.bodies
    }

    /// Block c's J3 and JinvM3 floats as the formation lays them out: its body A rows, then its body B rows.
    pub(crate) fn block_rows(&self, c: usize) -> (&'a [f32], &'a [f32]) {
        let block = self.blocks[c];
        let rows = 2 * block.start()..2 * (block.start() + block.count());
        (
            self.j[rows.clone()].as_flattened(),
            self.jinvm[rows].as_flattened(),
        )
    }

    fn index(&self, c: usize, side: usize, r: usize) -> usize {
        let block = self.blocks[c];
        2 * block.start() + side * block.count() + r
    }

    fn j_row(&self, c: usize, side: usize, r: usize) -> &'a Row {
        &self.j[self.index(c, side, r)]
    }

    fn jinvm_row(&self, c: usize, side: usize, r: usize) -> &'a Row {
        &self.jinvm[self.index(c, side, r)]
    }
}

/// Bullet's six-term f32 dot product, summed in the order the game's build adds it. That order was matched
/// against captured matrices and is not the one in Bullet's source.
fn dot6(lhs: &Row, rhs: &Row) -> f32 {
    let p = |lane: usize| lhs[lane] * rhs[lane];
    ((p(0) + p(2)) + p(1)) + (p(4) + (p(5) + p(6)))
}

/// btMatrixX::addElem: a zero sum is skipped, a zero element is set, any other element is added to.
fn add_elem(element: &mut f32, sum: f32) {
    if sum != 0.0 {
        if *element == 0.0 {
            *element = sum;
        } else {
            *element += sum;
        }
    }
}

/// Buffers the J-form math reuses from call to call, so that it allocates nothing once warm.
#[derive(Debug, Default)]
pub struct JScratch {
    block_of: Vec<u32>,
    sums: Vec<[f64; 6]>,
    joint_start: Vec<u32>,
    joint_fill: Vec<u32>,
    joints: Vec<(u32, u8)>,
}

impl JScratch {
    /// A as the J-form defines it, for the solve: elements on demand and A x from per-body sums.
    pub fn matrix<'f, 's>(&'s mut self, form: JForm<'f>, cfm: f32) -> JMatrix<'f, 's> {
        self.block_of.clear();
        self.block_of.resize(form.n, 0);
        for (c, block) in form.blocks.iter().enumerate() {
            self.block_of[block.start()..block.start() + block.count()].fill(c as u32);
        }
        self.sums.clear();
        self.sums.resize(form.bodies, [0.0; 6]);
        JMatrix {
            form,
            cfm,
            block_of: &self.block_of,
            sums: &mut self.sums,
        }
    }

    /// Writes A into `a` (n x n, row-major) exactly as createMLCPFast leaves it: Bullet's "Compute A" over
    /// each body's joint list, then the diagonal blocks, then `cfm` on the diagonal, then the lower triangle
    /// mirrored into the upper one.
    pub fn rebuild_dense(
        &mut self,
        form: &JForm,
        cfm: f32,
        a: &mut [f32],
    ) -> Result<(), JFormError> {
        let n = form.n;
        if a.len() != n * n {
            return Err(JFormError::MatrixSize {
                needed: n * n,
                found: a.len(),
            });
        }
        a.fill(0.0);
        self.fill_joints(form);
        for (c, block) in form.blocks.iter().enumerate() {
            for side in 0..2 {
                let Some(body) = block.body(side) else {
                    continue;
                };
                let earlier = self
                    .joints_of(body)
                    .iter()
                    .take_while(|&&(j0, _)| (j0 as usize) < c);
                for &(j0, other_side) in earlier {
                    let (j0, other_side) = (j0 as usize, usize::from(other_side));
                    let early = form.blocks[j0];
                    for i in 0..block.count() {
                        let lhs = form.jinvm_row(c, side, i);
                        let at = (block.start() + i) * n + early.start();
                        for (k, element) in a[at..at + early.count()].iter_mut().enumerate() {
                            add_elem(element, dot6(lhs, form.j_row(j0, other_side, k)));
                        }
                    }
                }
            }
        }
        for (c, block) in form.blocks.iter().enumerate() {
            for i in 0..block.count() {
                let at = (block.start() + i) * n + block.start();
                for (k, element) in a[at..at + block.count()].iter_mut().enumerate() {
                    *element = dot6(form.jinvm_row(c, 0, i), form.j_row(c, 0, k));
                    if block.body_b >= 0 {
                        add_elem(element, dot6(form.jinvm_row(c, 1, i), form.j_row(c, 1, k)));
                    }
                }
            }
        }
        for i in 0..n {
            a[i * n + i] += cfm;
        }
        for r in 0..n {
            for c in 0..r {
                a[c * n + r] = a[r * n + c];
            }
        }
        Ok(())
    }

    /// Each body's joints as createMLCPFast lists them: (block, side of that block on the body), in block
    /// order, stored flat with a start index per body.
    fn fill_joints(&mut self, form: &JForm) {
        self.joint_start.clear();
        self.joint_start.resize(form.bodies + 1, 0);
        for block in form.blocks {
            for side in 0..2 {
                if let Some(body) = block.body(side) {
                    self.joint_start[body + 1] += 1;
                }
            }
        }
        for body in 0..form.bodies {
            self.joint_start[body + 1] += self.joint_start[body];
        }
        self.joints.clear();
        self.joints
            .resize(self.joint_start[form.bodies] as usize, (0, 0));
        self.joint_fill.clear();
        self.joint_fill
            .extend_from_slice(&self.joint_start[..form.bodies]);
        for (c, block) in form.blocks.iter().enumerate() {
            for side in 0..2u8 {
                if let Some(body) = block.body(usize::from(side)) {
                    let at = &mut self.joint_fill[body];
                    self.joints[*at as usize] = (c as u32, side);
                    *at += 1;
                }
            }
        }
    }

    fn joints_of(&self, body: usize) -> &[(u32, u8)] {
        &self.joints[self.joint_start[body] as usize..self.joint_start[body + 1] as usize]
    }
}

/// A given through its J-form. Elements are built by the same operations [`JScratch::rebuild_dense`] does,
/// so they are bit-equal to its A. A x comes from per-body sums in f64, `u_body = sum of J_k x_k` over the
/// rows on that body, so `(A x)_i = JinvM_i . u_bodyA + JinvM_i . u_bodyB + cfm x_i`, without the rounding
/// to f32 that the dense A carries. That identity holds for the game's J-forms: JinvM = J M^-1 per body with
/// a symmetric M^-1, the two sides of a block on different bodies, and a side with no body holding zero rows.
#[derive(Debug)]
pub struct JMatrix<'f, 's> {
    form: JForm<'f>,
    cfm: f32,
    block_of: &'s [u32],
    sums: &'s mut [[f64; 6]],
}

impl JMatrix<'_, '_> {
    /// `A[i][j]` as [`JScratch::rebuild_dense`] leaves it.
    #[inline(always)]
    pub fn element(&self, i: usize, j: usize) -> f32 {
        let form = &self.form;
        let (bi, bj) = (self.block_of[i] as usize, self.block_of[j] as usize);
        let mut element = 0.0;
        if bi == bj {
            // Inside one block the formation writes both triangles, then the lower one is mirrored.
            let block = form.blocks[bi];
            let (r, s) = (i.max(j) - block.start(), i.min(j) - block.start());
            element = dot6(form.jinvm_row(bi, 0, r), form.j_row(bi, 0, s));
            if block.body_b >= 0 {
                add_elem(
                    &mut element,
                    dot6(form.jinvm_row(bi, 1, r), form.j_row(bi, 1, s)),
                );
            }
            if i == j {
                element += self.cfm;
            }
            return element;
        }
        // "Compute A" walks the later block's rows; the earlier block's element is its mirror.
        let (r, s, late, early) = if bi > bj {
            (i, j, bi, bj)
        } else {
            (j, i, bj, bi)
        };
        let (late_block, early_block) = (form.blocks[late], form.blocks[early]);
        let (r, s) = (r - late_block.start(), s - early_block.start());
        for side in 0..2 {
            let Some(body) = late_block.body(side) else {
                continue;
            };
            for other_side in 0..2 {
                if early_block.body(other_side) == Some(body) {
                    add_elem(
                        &mut element,
                        dot6(
                            form.jinvm_row(late, side, r),
                            form.j_row(early, other_side, s),
                        ),
                    );
                }
            }
        }
        element
    }
}

impl Matrix for JMatrix<'_, '_> {
    fn n(&self) -> usize {
        self.form.n
    }

    #[inline(always)]
    fn diagonal(&self, i: usize) -> f32 {
        self.element(i, i)
    }

    /// Fills the per-body sums for `x` (n values); [`JMatrix::row_dot`] reads them.
    #[inline(always)]
    fn prepare(&mut self, x: &[f64]) {
        let form = &self.form;
        debug_assert_eq!(x.len(), form.n, "x has one value per row");
        self.sums.fill([0.0; 6]);
        for (c, block) in form.blocks.iter().enumerate() {
            for side in 0..2 {
                let Some(body) = block.body(side) else {
                    continue;
                };
                for r in 0..block.count() {
                    let x_k = x[block.start() + r];
                    if x_k == 0.0 {
                        continue;
                    }
                    let j = form.j_row(c, side, r);
                    for (u, &lane) in self.sums[body].iter_mut().zip(&LANES) {
                        *u += f64::from(j[lane]) * x_k;
                    }
                }
            }
        }
    }

    /// `(A x)_i`. `x` must be the slice last given to [`JMatrix::prepare`]: the J part comes from the sums
    /// `prepare` left, and only the cfm term reads `x[i]` here.
    #[inline(always)]
    fn row_dot(&self, i: usize, x: &[f64]) -> f64 {
        let form = &self.form;
        debug_assert_eq!(x.len(), form.n, "x has one value per row");
        let c = self.block_of[i] as usize;
        let block = form.blocks[c];
        let r = i - block.start();
        let mut sum = f64::from(self.cfm) * x[i];
        for side in 0..2 {
            let Some(body) = block.body(side) else {
                continue;
            };
            let jinvm = form.jinvm_row(c, side, r);
            for (&u, &lane) in self.sums[body].iter().zip(&LANES) {
                sum += f64::from(jinvm[lane]) * u;
            }
        }
        sum
    }
}

impl Elements for JMatrix<'_, '_> {
    /// [`JMatrix::element`] for every column, walked in runs of columns inside one block: one shared-body
    /// decision per run, and a run whose blocks share no body is all zeros. A cross-block element here is
    /// `0.0 + s1 (+ s2)` over its (late side, early side) pairs, which is `add_elem`'s result bit for bit: the
    /// sum starts at +0.0 and never becomes -0.0, so a zero term leaves it and a nonzero term on +0.0 gives
    /// the term.
    #[inline(always)]
    fn gather(&self, i: usize, cols: &[usize], out: &mut [f64]) {
        debug_assert_eq!(cols.len(), out.len(), "one output per column");
        let form = &self.form;
        let home = self.block_of[i] as usize;
        let home_row = i - form.blocks[home].start();
        let mut k = 0;
        while k < cols.len() {
            let index = self.block_of[cols[k]] as usize;
            let block = form.blocks[index];
            let rows = block.start()..block.start() + block.count();
            let end = k + cols[k..]
                .iter()
                .take_while(|col| rows.contains(col))
                .count();
            let (run, run_out) = (&cols[k..end], &mut out[k..end]);
            k = end;
            if index == home {
                for (o, &col) in run_out.iter_mut().zip(run) {
                    *o = f64::from(self.element(i, col));
                }
                continue;
            }
            let home_is_late = home > index;
            let (late, early) = if home_is_late {
                (home, index)
            } else {
                (index, home)
            };
            let (late_block, early_block) = (form.blocks[late], form.blocks[early]);
            // A J-form never names one body on both sides of a block, so each late side meets at most one
            // early side.
            let mut pairs = [(0, 0); 2];
            let mut count = 0;
            for side in 0..2 {
                let Some(body) = late_block.body(side) else {
                    continue;
                };
                for other_side in 0..2 {
                    if early_block.body(other_side) == Some(body) {
                        pairs[count] = (side, other_side);
                        count += 1;
                    }
                }
            }
            if count == 0 {
                run_out.fill(0.0);
                continue;
            }
            for (o, &col) in run_out.iter_mut().zip(run) {
                let (r, s) = if home_is_late {
                    (home_row, col - block.start())
                } else {
                    (col - block.start(), home_row)
                };
                let mut element = 0.0f32;
                for &(side, other_side) in &pairs[..count] {
                    element += dot6(
                        form.jinvm_row(late, side, r),
                        form.j_row(early, other_side, s),
                    );
                }
                *o = f64::from(element);
            }
        }
    }

    #[inline(always)]
    fn subtract_row(&self, i: usize, cols: &[usize], x_i: f64, rhs: &mut [f64]) {
        debug_assert_eq!(cols.len(), rhs.len(), "one value per column");
        for (r, &col) in rhs.iter_mut().zip(cols) {
            *r -= f64::from(self.element(i, col)) * x_i;
        }
    }
}

#[cfg(test)]
mod tests;
