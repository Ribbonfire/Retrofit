//! The active set's systems `A_SS x = r`, solved in body space.
//!
//! By Woodbury, `A_SS = cfm I + K_S W~ K_S^T` gives `x = (r - K_S u) / cfm` with `H u = K_S^T r / cfm`, where
//! `H = M~ + K_S^T K_S / cfm` and M~ = W~^-1 per body. H has a 6 x 6 block per body and one per pair of bodies a
//! set row joins, so its Cholesky factor L lives in the form's filled [`Pattern`](super::pattern::Pattern), one
//! block per slot (rows on the later body, columns on the earlier), and its size follows the bodies, not the rows.
//!
//! A set change re-assembles the blocks its rows touch and recomputes, left-looking in elimination order, only
//! their columns of L and those columns' elimination-tree ancestors; every other column is kept. A removal is
//! lazy: it marks the row, and the next extend compacts the set and refactors once.

use super::form::BodyForm;
use super::mat6::{self, Mat6, Vec6, ZERO, dot};
use super::pattern::NONE;
use crate::active_set::SetFactor;
use crate::factor::NotPositive;
use crate::matrix::Matrix;

#[derive(Debug, Default)]
pub(crate) struct BodyFactor {
    /// The set: A's row at each position, and per position whether it was removed since the last extend.
    rows: Vec<usize>,
    gone: Vec<bool>,
    dirty: bool,
    /// Per row whether it is in the set, removals counted at once; the rows changed since the last refactor.
    in_set: Vec<bool>,
    changed: Vec<usize>,
    /// Whether the next refactor is the first since `factor`, which assembles and factors everything.
    first: bool,
    /// Per slot H's assembled block and L's block; per body 1 / L's diagonal.
    assembled: Vec<Mat6>,
    l: Vec<Mat6>,
    inv: Vec<Vec6>,
    // A refactor's own: per slot whether it is re-assembled, per body whether its column is recomputed.
    stale: Vec<bool>,
    affected: Vec<bool>,
    /// A solve's u, per body.
    u: Vec<Vec6>,
}

impl BodyFactor {
    /// A's row at each position of the set.
    pub(crate) fn rows(&self) -> &[usize] {
        &self.rows
    }

    /// Factors H over the set `rows` from scratch.
    pub(crate) fn factor(&mut self, a: &BodyForm, rows: &[usize]) -> Result<(), NotPositive> {
        self.rows.clear();
        self.gone.clear();
        self.dirty = true;
        self.first = true;
        self.changed.clear();
        self.in_set.clear();
        self.in_set.resize(a.n(), false);
        self.extend(a, rows)
    }

    /// Marks the row at `position` for removal; positions stay valid until the next extend.
    pub(crate) fn remove(&mut self, position: usize) {
        self.gone[position] = true;
        self.dirty = true;
        let row = self.rows[position];
        self.in_set[row] = false;
        self.changed.push(row);
    }

    /// Drops the removed rows, appends `new_rows` and refactors what the changes reach. After an error L is left
    /// half rebuilt, so the next call has to be `factor`; the active set ends the solve there, and every solve
    /// starts with `factor`.
    pub(crate) fn extend(&mut self, a: &BodyForm, new_rows: &[usize]) -> Result<(), NotPositive> {
        debug_assert!(
            new_rows.iter().all(|&i| a.pattern().can_enter(i)),
            "a row the pattern leaves out enters the set"
        );
        if self.dirty {
            let mut position = 0;
            self.rows.retain(|_| {
                let keep = !self.gone[position];
                position += 1;
                keep
            });
        }
        self.rows.extend_from_slice(new_rows);
        self.gone.clear();
        self.gone.resize(self.rows.len(), false);
        for &row in new_rows {
            self.in_set[row] = true;
        }
        self.changed.extend_from_slice(new_rows);
        if self.dirty || !new_rows.is_empty() {
            self.dirty = false;
            self.refactor(a)?;
        }
        Ok(())
    }

    fn refactor(&mut self, a: &BodyForm) -> Result<(), NotPositive> {
        let pattern = a.pattern();
        let (bodies, slots) = (pattern.bodies(), pattern.slots());
        let first = self.first;
        self.first = false;
        if first {
            for blocks in [&mut self.assembled, &mut self.l] {
                blocks.clear();
                blocks.resize(slots, ZERO);
            }
            self.inv.clear();
            self.inv.resize(bodies, [0.0; 6]);
        }
        self.stale.clear();
        self.stale.resize(slots, first);
        self.affected.clear();
        self.affected.resize(bodies, first);
        if !first {
            for &i in &self.changed {
                for side in a.sides_of(i) {
                    self.stale[side.body as usize] = true;
                }
                if let Some(slot) = pattern.row_slot(i) {
                    self.stale[slot] = true;
                }
            }
        }
        self.changed.clear();
        let scale = 1.0 / a.cfm();
        for slot in 0..slots {
            if !self.stale[slot] {
                continue;
            }
            self.assembled[slot] = if slot < bodies {
                self.body_block(a, slot, scale)
            } else {
                self.pair_block(a, slot, scale)
            };
            let mut column = pattern.slot_column(slot);
            while column != NONE && !self.affected[column as usize] {
                self.affected[column as usize] = true;
                column = pattern.parent(column as usize);
            }
        }
        for &q in pattern.order() {
            let q = q as usize;
            if self.affected[q] {
                self.recompute_column(a, q)?;
            }
        }
        Ok(())
    }

    /// H's diagonal block of `body`: M~ plus K K^T / cfm over the body's set rows, lower triangle.
    fn body_block(&self, a: &BodyForm, body: usize, scale: f64) -> Mat6 {
        let mut block = *a.mass(body);
        for &(i, side) in a.pattern().body_rows(body) {
            if !self.in_set[i as usize] {
                continue;
            }
            let k = &a.sides_of(i as usize)[usize::from(side)].k;
            for r in 0..6 {
                let kr = k[r] * scale;
                for s in 0..=r {
                    block[r][s] += kr * k[s];
                }
            }
        }
        block
    }

    /// H's off-diagonal block at `slot`: K_later K_earlier^T / cfm over the set rows behind it.
    fn pair_block(&self, a: &BodyForm, slot: usize, scale: f64) -> Mat6 {
        let mut block = ZERO;
        for &i in a.pattern().slot_rows(slot) {
            let i = i as usize;
            if !self.in_set[i] {
                continue;
            }
            let sides = a.sides_of(i);
            let later = a.pattern().later_side(i);
            let (p, q) = (&sides[later].k, &sides[1 - later].k);
            for (row, &kp) in block.iter_mut().zip(p) {
                let kr = kp * scale;
                for (value, &kq) in row.iter_mut().zip(q) {
                    *value += kr * kq;
                }
            }
        }
        block
    }

    /// Column q of L from its assembled blocks and the earlier columns' contributions.
    fn recompute_column(&mut self, a: &BodyForm, q: usize) -> Result<(), NotPositive> {
        let pattern = a.pattern();
        let mut lqq = self.assembled[q];
        for c in pattern.contributions(q) {
            let (la, lb) = (&self.l[c.a as usize], &self.l[c.b as usize]);
            for r in 0..6 {
                for s in 0..=r {
                    lqq[r][s] -= dot(&la[r], &lb[s]);
                }
            }
        }
        let mut inv = [0.0; 6];
        mat6::cholesky(&mut lqq, 6, &mut inv, 0.0)?;
        self.l[q] = lqq;
        self.inv[q] = inv;
        for &(_, slot) in pattern.column_of(q) {
            let slot = slot as usize;
            let mut block = self.assembled[slot];
            for c in pattern.contributions(slot) {
                let (la, lb) = (&self.l[c.a as usize], &self.l[c.b as usize]);
                for (row, la_row) in block.iter_mut().zip(la) {
                    for (value, lb_row) in row.iter_mut().zip(lb) {
                        *value -= dot(la_row, lb_row);
                    }
                }
            }
            // X L_qq^T = block, row by row.
            for row in &mut block {
                for j in 0..6 {
                    row[j] = (row[j] - dot(&lqq[j][..j], &row[..j])) * inv[j];
                }
            }
            self.l[slot] = block;
        }
        Ok(())
    }

    /// Solves `A_SS x = rhs` in place; `rhs` holds one value per position of the set.
    pub(crate) fn substitute(&mut self, a: &BodyForm, rhs: &mut [f64]) {
        let scale = 1.0 / a.cfm();
        self.u.clear();
        self.u.resize(a.pattern().bodies(), [0.0; 6]);
        for (&i, &r) in self.rows.iter().zip(rhs.iter()) {
            let r = r * scale;
            for side in a.sides_of(i) {
                for (u, k) in self.u[side.body as usize].iter_mut().zip(&side.k) {
                    *u += k * r;
                }
            }
        }
        self.tree_solve(a);
        for (&i, value) in self.rows.iter().zip(rhs.iter_mut()) {
            let mut ku = 0.0;
            for side in a.sides_of(i) {
                ku += dot(&side.k, &self.u[side.body as usize]);
            }
            *value = (*value - ku) * scale;
        }
    }

    /// H u = u in place: L forward over the elimination order, L^T backward in reverse.
    fn tree_solve(&mut self, a: &BodyForm) {
        let pattern = a.pattern();
        for &q in pattern.order() {
            let q = q as usize;
            let mut y = self.u[q];
            mat6::forward(&self.l[q], &self.inv[q], 6, &mut y);
            self.u[q] = y;
            for &(p, slot) in pattern.column_of(q) {
                let block = &self.l[slot as usize];
                for (u, row) in self.u[p as usize].iter_mut().zip(block) {
                    *u -= dot(row, &y);
                }
            }
        }
        for &q in pattern.order().iter().rev() {
            let q = q as usize;
            let mut v = self.u[q];
            for &(p, slot) in pattern.column_of(q) {
                let block = &self.l[slot as usize];
                for (row, &up) in block.iter().zip(&self.u[p as usize]) {
                    for (vk, lk) in v.iter_mut().zip(row) {
                        *vk -= lk * up;
                    }
                }
            }
            mat6::backward(&self.l[q], &self.inv[q], 6, &mut v);
            self.u[q] = v;
        }
    }
}

impl SetFactor<BodyForm> for BodyFactor {
    #[inline(always)]
    fn rows(&self) -> &[usize] {
        BodyFactor::rows(self)
    }

    #[inline(always)]
    fn factor(&mut self, a: &BodyForm, rows: &[usize]) -> Result<(), NotPositive> {
        BodyFactor::factor(self, a, rows)
    }

    #[inline(always)]
    fn remove(&mut self, position: usize) {
        BodyFactor::remove(self, position);
    }

    #[inline(always)]
    fn extend(&mut self, a: &BodyForm, rows: &[usize]) -> Result<(), NotPositive> {
        BodyFactor::extend(self, a, rows)
    }

    /// The form prepared with x, which is zero on the set's rows, gives `(A x_F)_i` for every set row at once,
    /// so the fixed rows need no list.
    fn solve_set(
        &mut self,
        a: &mut BodyForm,
        b: &[f64],
        x: &mut [f64],
        _fixed_nonzero: &[usize],
        rhs: &mut [f64],
    ) {
        a.prepare(x);
        let m = self.rows.len();
        for (value, &row) in rhs.iter_mut().zip(&self.rows) {
            *value = b[row] - a.row_dot(row, x);
        }
        self.substitute(a, &mut rhs[..m]);
        for (&row, &value) in self.rows.iter().zip(rhs.iter()) {
            x[row] = value;
        }
    }
}

#[cfg(test)]
mod tests;
