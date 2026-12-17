//! A problem's independent parts, solved one after another.
//!
//! Rows on blocks that share no body, directly or through other blocks, have no element of A between them, so a
//! problem falls apart into the connected components of the bodies its blocks join: a block with one body belongs
//! to that body's part, a block with none is a part of its own. Each part is a box LCP on its own rows, and the
//! solve's cost grows faster than its size, so the parts cost less than the whole: measured 3-26x less on piles of
//! builds, about half on two builds in one call.
//!
//! A part's arithmetic is the whole call's: its rows keep their order and their J rows, and its bodies are
//! numbered from 0 in order of appearance, which only the per-body sums' indices see. The answers equal the whole
//! call's on every captured problem, but not on every call the game makes: a part can take another active-set
//! path than the whole does, and about 0.9 % of live calls differed from the whole, all at rounding (at most
//! 2.8e-8 relative).

use crate::active_set::{SolveError, Solver};
use crate::jform::{Block, JForm, JScratch};
use crate::problem::Problem;

/// How a split solve ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Split {
    /// Every part was answered; the answer is in [`Parts::answer`].
    Answered { parts: usize },
    /// The problem is one part: solve it whole.
    OnePart,
    /// A limit dependency joins rows of two parts: solve it whole.
    CrossingDependency,
    /// A part's solve failed, and nothing was answered.
    Failed(SolveError),
}

/// The buffers of split solves, reused from call to call so that a warm one allocates nothing.
#[derive(Debug, Default)]
pub struct Parts {
    /// Union-find over the call's bodies.
    parent: Vec<u32>,
    /// A root body's part; `NONE` until one of its blocks is met.
    part_of_root: Vec<u32>,
    part_of_block: Vec<u32>,
    part_of_row: Vec<u32>,
    /// Each row's index inside its part.
    local_row: Vec<u32>,
    /// Rows per part while `local_row` is filled, then the blocks' counting sort by part.
    count: Vec<u32>,
    /// The blocks of part p are `order[part_start[p]..part_start[p + 1]]`, in row order.
    part_start: Vec<u32>,
    order: Vec<u32>,
    /// A body's id inside the part being built, -1 outside it, and the bodies to reset after it.
    local_body: Vec<i32>,
    seen_bodies: Vec<u32>,
    /// The part being built: its J-form, its problem, its rows in the whole call, and its answer.
    j: Vec<f32>,
    jinvm: Vec<f32>,
    blocks: Vec<Block>,
    b: Vec<f32>,
    lo: Vec<f32>,
    hi: Vec<f32>,
    dep: Vec<i32>,
    rows: Vec<u32>,
    x: Vec<f32>,
    jscratch: JScratch,
    answer: Vec<f32>,
    /// Per part, the largest difference and magnitude `relative_difference` found.
    spread: Vec<(f64, f64)>,
}

const NONE: u32 = u32::MAX;

impl Parts {
    /// Solves `problem` on the A that `form` and `cfm` define, part by part. The answer is written to
    /// [`Parts::answer`], and only when every part is answered; the other outcomes leave the problem to be
    /// solved whole.
    pub fn solve(
        &mut self,
        solver: &mut Solver,
        form: &JForm<'_>,
        cfm: f32,
        problem: &Problem<'_>,
    ) -> Split {
        let n = form.n();
        if problem.n() != n {
            return Split::Failed(SolveError::SizeMismatch {
                matrix: n,
                problem: problem.n(),
                answer: n,
            });
        }
        let parts = self.partition(form);
        if parts < 2 {
            return Split::OnePart;
        }
        if !self.number_rows(form, problem, parts) {
            return Split::CrossingDependency;
        }
        self.sort_blocks(parts);
        self.answer.clear();
        self.answer.resize(n, 0.0);
        self.local_body.clear();
        self.local_body.resize(form.bodies(), -1);
        for part in 0..parts {
            let bodies = self.gather(form, problem, part);
            if let Err(error) = self.solve_part(solver, cfm, bodies) {
                return Split::Failed(error);
            }
            for (&row, &x) in self.rows.iter().zip(&self.x) {
                self.answer[row as usize] = x;
            }
        }
        Split::Answered { parts }
    }

    /// The last solve's answer, whole only when that solve ended [`Split::Answered`]: a failed one leaves the parts
    /// answered before it, and the other outcomes leave an earlier solve's.
    pub fn answer(&self) -> &[f32] {
        &self.answer
    }

    /// How far `whole`, the whole call's answer, lies from the parts' answer of the last solve, which ended
    /// [`Split::Answered`]: per part, the largest difference over the larger side's largest magnitude, and the
    /// largest of those. A part's own scale keeps a part of small forces from hiding behind a large one, so this is
    /// never below the same measure taken over the whole call. A value that is not finite on either side, or another
    /// length, makes it infinite.
    pub fn relative_difference(&mut self, whole: &[f32]) -> f64 {
        if whole.len() != self.answer.len() || whole.len() != self.part_of_row.len() {
            return f64::INFINITY;
        }
        let parts = self.part_start.len().saturating_sub(1);
        self.spread.clear();
        self.spread.resize(parts, (0.0, 0.0));
        for ((&a, &b), &part) in whole.iter().zip(&self.answer).zip(&self.part_of_row) {
            if !a.is_finite() || !b.is_finite() {
                return f64::INFINITY;
            }
            let (a, b) = (f64::from(a), f64::from(b));
            // A part past the count can only follow a solve that did not end answered.
            let Some((difference, scale)) = self.spread.get_mut(part as usize) else {
                return f64::INFINITY;
            };
            *difference = difference.max((a - b).abs());
            *scale = scale.max(a.abs()).max(b.abs());
        }
        self.spread
            .iter()
            .map(|&(difference, scale)| {
                if scale == 0.0 {
                    0.0
                } else {
                    difference / scale
                }
            })
            .fold(0.0, f64::max)
    }

    // Each block's part in `part_of_block`, numbered by first appearance in row order; returns the part count.
    fn partition(&mut self, form: &JForm<'_>) -> usize {
        let bodies = form.bodies();
        self.parent.clear();
        self.parent.extend(0..bodies as u32);
        for block in form.blocks() {
            if let (Ok(a), Ok(b)) = (u32::try_from(block.body_a), u32::try_from(block.body_b)) {
                let (a, b) = (find(&mut self.parent, a), find(&mut self.parent, b));
                self.parent[a.max(b) as usize] = a.min(b);
            }
        }
        self.part_of_root.clear();
        self.part_of_root.resize(bodies, NONE);
        self.part_of_block.clear();
        let mut parts = 0;
        for block in form.blocks() {
            let body = if block.body_a >= 0 {
                block.body_a
            } else {
                block.body_b
            };
            let part = match u32::try_from(body) {
                Err(_) => {
                    parts += 1;
                    parts - 1
                }
                Ok(body) => {
                    let root = find(&mut self.parent, body) as usize;
                    if self.part_of_root[root] == NONE {
                        self.part_of_root[root] = parts;
                        parts += 1;
                    }
                    self.part_of_root[root]
                }
            };
            self.part_of_block.push(part);
        }
        parts as usize
    }

    // Every row's part and its index inside the part; false when a limit dependency crosses parts.
    fn number_rows(&mut self, form: &JForm<'_>, problem: &Problem<'_>, parts: usize) -> bool {
        self.count.clear();
        self.count.resize(parts, 0);
        self.part_of_row.clear();
        self.local_row.clear();
        for (c, block) in form.blocks().iter().enumerate() {
            let part = self.part_of_block[c];
            for _ in 0..block.rows {
                self.part_of_row.push(part);
                self.local_row.push(self.count[part as usize]);
                self.count[part as usize] += 1;
            }
        }
        (0..form.n()).all(|i| {
            problem
                .dependency(i)
                .is_none_or(|d| self.part_of_row[d] == self.part_of_row[i])
        })
    }

    // A stable counting sort of the blocks by part.
    fn sort_blocks(&mut self, parts: usize) {
        self.part_start.clear();
        self.part_start.resize(parts + 1, 0);
        for &part in &self.part_of_block {
            self.part_start[part as usize + 1] += 1;
        }
        for p in 0..parts {
            self.part_start[p + 1] += self.part_start[p];
        }
        self.count.clear();
        self.count.extend_from_slice(&self.part_start[..parts]);
        self.order.clear();
        self.order.resize(self.part_of_block.len(), 0);
        for (c, &part) in self.part_of_block.iter().enumerate() {
            let at = &mut self.count[part as usize];
            self.order[*at as usize] = c as u32;
            *at += 1;
        }
    }

    // Copies part `part` out of the whole call: its J rows, its blocks with local rows and bodies, its vectors with
    // local dependencies, and its rows in the whole. Returns its body count.
    fn gather(&mut self, form: &JForm<'_>, problem: &Problem<'_>, part: usize) -> usize {
        for v in [
            &mut self.j,
            &mut self.jinvm,
            &mut self.b,
            &mut self.lo,
            &mut self.hi,
        ] {
            v.clear();
        }
        self.blocks.clear();
        self.dep.clear();
        self.rows.clear();
        let blocks =
            &self.order[self.part_start[part] as usize..self.part_start[part + 1] as usize];
        let mut next_row = 0;
        for &c in blocks {
            let c = c as usize;
            let block = form.blocks()[c];
            let (j, jinvm) = form.block_rows(c);
            self.j.extend_from_slice(j);
            self.jinvm.extend_from_slice(jinvm);
            let mut local = |body: i32| match usize::try_from(body) {
                Err(_) => body,
                Ok(body) => {
                    if self.local_body[body] < 0 {
                        self.local_body[body] = self.seen_bodies.len() as i32;
                        self.seen_bodies.push(body as u32);
                    }
                    self.local_body[body]
                }
            };
            self.blocks.push(Block {
                row: next_row,
                rows: block.rows,
                body_a: local(block.body_a),
                body_b: local(block.body_b),
            });
            next_row += block.rows;
            let first = block.row as usize;
            for r in first..first + block.rows as usize {
                self.b.push(problem.b()[r]);
                self.lo.push(problem.lo()[r]);
                self.hi.push(problem.hi()[r]);
                self.dep.push(
                    problem
                        .dependency(r)
                        .map_or(-1, |d| self.local_row[d] as i32),
                );
                self.rows.push(r as u32);
            }
        }
        let bodies = self.seen_bodies.len();
        for &body in &self.seen_bodies {
            self.local_body[body as usize] = -1;
        }
        self.seen_bodies.clear();
        bodies
    }

    // Solves the gathered part into `x`.
    fn solve_part(
        &mut self,
        solver: &mut Solver,
        cfm: f32,
        bodies: usize,
    ) -> Result<(), SolveError> {
        let m = self.rows.len();
        self.x.clear();
        self.x.resize(m, 0.0);
        let form = JForm::new(m, &self.j, &self.jinvm, &self.blocks, bodies)
            .expect("a gathered part covers its rows in order and counts its bodies");
        let problem = Problem::new(&self.b, &self.lo, &self.hi, &self.dep).expect(
            "a gathered part's vectors share its length and its dependencies stay inside it",
        );
        let mut matrix = self.jscratch.matrix(form, cfm);
        solver.solve(&mut matrix, &problem, &mut self.x)
    }
}

// The root of `i`, halving the path on the way.
fn find(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        let up = parent[parent[i as usize] as usize];
        parent[i as usize] = up;
        i = up;
    }
    i
}

#[cfg(test)]
mod tests;
