//! Where H = M~ + K_S^T K_S / cfm can hold blocks, for every set the active set may reach.
//!
//! H has a 6 x 6 block per moving body and one per pair of bodies a row joins, so its blocks follow the body
//! graph. The bodies are eliminated in minimum-degree order; eliminating a body joins all its later neighbours,
//! and the blocks that adds (the fill) complete the filled pattern, in which every set's H and its factor L fit.
//! A row that can never be in the set adds no edge.
//!
//! The factor recomputes L left-looking, column by column, and only the columns a set change reaches: those
//! holding a changed block and their elimination-tree ancestors (a change in A reaches a path up the tree; Davis
//! and Hager). So the pattern keeps each column's later bodies and their slots, and each slot's contributions from
//! earlier columns (`target -= L_a L_b^T`) in elimination order. Every list is counted into reused buffers, so a
//! warm build allocates nothing.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use super::form::Side;

pub(crate) const NONE: u32 = u32::MAX;

/// One contribution to a slot from an earlier column: `-L_a L_b^T` from that column's slots `a` and `b`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Contribution {
    pub(crate) a: u32,
    pub(crate) b: u32,
}

const NO_CONTRIBUTION: Contribution = Contribution { a: NONE, b: NONE };

/// The filled pattern of one call's H, built in place and reused from call to call.
#[derive(Debug, Default)]
pub(crate) struct Pattern {
    bodies: usize,
    slots: usize,
    /// Per row, whether it can be in the set.
    enters: Vec<bool>,
    /// The bodies in elimination order.
    order: Vec<u32>,
    /// Per body its column: the later bodies with a filled block and the block's slot, bodies ascending.
    column_start: Vec<u32>,
    column: Vec<(u32, u32)>,
    /// Per body its elimination-tree parent, the earliest later body in its column.
    parent: Vec<u32>,
    /// Per slot the column it lies in; a body's diagonal slot is its own number.
    slot_column: Vec<u32>,
    contribution_start: Vec<u32>,
    contribution: Vec<Contribution>,
    /// Per row that joins two bodies and can be in the set, the slot of its block and which side is the later
    /// body.
    row_slot: Vec<u32>,
    later_side: Vec<u8>,
    /// Of the rows that can be in the set: per body the (row, side) pairs on it, per slot the rows behind it.
    body_rows_start: Vec<u32>,
    body_rows: Vec<(u32, u8)>,
    slot_rows_start: Vec<u32>,
    slot_rows: Vec<u32>,
    // Scratch for `build`.
    graph: Vec<Vec<u32>>,
    heap: BinaryHeap<Reverse<(usize, u32)>>,
    alive: Vec<bool>,
    position: Vec<u32>,
    structure_at: Vec<(u32, u32)>,
    structure: Vec<u32>,
    first_slot: Vec<u32>,
    updates: Vec<(u32, Contribution)>,
    fill: Vec<u32>,
}

/// Row i's sides on moving bodies.
fn row_sides<'a>(sides: &'a [[Side; 2]], counts: &[u8], i: usize) -> &'a [Side] {
    &sides[i][..usize::from(counts[i])]
}

impl Pattern {
    /// The pattern for `bodies` moving bodies and the rows' sides (`counts[i]` of `sides[i]` used), of which the
    /// rows `can_enter` names can be in the set.
    pub(crate) fn build(
        &mut self,
        bodies: usize,
        sides: &[[Side; 2]],
        counts: &[u8],
        can_enter: impl Fn(usize) -> bool,
    ) {
        self.bodies = bodies;
        self.enters.clear();
        self.enters.extend((0..sides.len()).map(can_enter));
        for list in &mut self.graph {
            list.clear();
        }
        if self.graph.len() < bodies {
            self.graph.resize_with(bodies, Vec::new);
        }
        for i in 0..sides.len() {
            if let [p, q] = row_sides(sides, counts, i)
                && self.enters[i]
            {
                insert_sorted(&mut self.graph[p.body as usize], q.body);
                insert_sorted(&mut self.graph[q.body as usize], p.body);
            }
        }
        self.eliminate();
        self.number_slots();
        self.build_tree();
        self.build_contributions();
        self.build_rows(sides, counts);
    }

    /// Minimum-degree elimination of the body graph, ties to the lower body; each body's later neighbours at its
    /// elimination become its structure.
    fn eliminate(&mut self) {
        let bodies = self.bodies;
        self.heap.clear();
        self.heap
            .extend((0..bodies).map(|v| Reverse((self.graph[v].len(), v as u32))));
        self.alive.clear();
        self.alive.resize(bodies, true);
        self.order.clear();
        self.structure.clear();
        self.structure_at.clear();
        self.structure_at.resize(bodies, (0, 0));
        while let Some(Reverse((degree, v))) = self.heap.pop() {
            let vi = v as usize;
            if !self.alive[vi] || degree != self.graph[vi].len() {
                continue;
            }
            self.alive[vi] = false;
            self.order.push(v);
            let start = self.structure.len();
            self.structure.extend_from_slice(&self.graph[vi]);
            self.graph[vi].clear();
            self.structure_at[vi] = (start as u32, (self.structure.len() - start) as u32);
            let neighbours = &self.structure[start..];
            for &u in neighbours {
                remove_sorted(&mut self.graph[u as usize], v);
            }
            for (x, &u) in neighbours.iter().enumerate() {
                for &y in &neighbours[x + 1..] {
                    insert_sorted(&mut self.graph[u as usize], y);
                    insert_sorted(&mut self.graph[y as usize], u);
                }
            }
            for &u in neighbours {
                self.heap.push(Reverse((self.graph[u as usize].len(), u)));
            }
        }
        self.position.clear();
        self.position.resize(bodies, 0);
        for (k, &v) in self.order.iter().enumerate() {
            self.position[v as usize] = k as u32;
        }
    }

    /// The diagonal blocks take slots 0..bodies, then each column's blocks follow in elimination order.
    fn number_slots(&mut self) {
        let bodies = self.bodies;
        self.first_slot.clear();
        self.first_slot.resize(bodies, 0);
        let mut next = bodies as u32;
        for &q in &self.order {
            self.first_slot[q as usize] = next;
            next += self.structure_at[q as usize].1;
        }
        self.slots = next as usize;
        self.column_start.clear();
        self.column.clear();
        for body in 0..bodies {
            self.column_start.push(self.column.len() as u32);
            let (at, len) = self.structure_at[body];
            let later = &self.structure[at as usize..(at + len) as usize];
            let first = self.first_slot[body];
            self.column
                .extend(later.iter().zip(first..).map(|(&p, slot)| (p, slot)));
        }
        self.column_start.push(self.column.len() as u32);
    }

    /// The slot of the block at (later body `p`, earlier body `q`), which the fill guarantees.
    fn slot(&self, p: u32, q: u32) -> u32 {
        let (at, len) = self.structure_at[q as usize];
        let k = self.structure[at as usize..(at + len) as usize]
            .binary_search(&p)
            .unwrap_or_else(|_| unreachable!("the fill puts a block at every pair a column joins"));
        self.first_slot[q as usize] + k as u32
    }

    fn build_tree(&mut self) {
        self.parent.clear();
        for q in 0..self.bodies {
            let parent = self
                .column_of(q)
                .iter()
                .map(|&(p, _)| p)
                .min_by_key(|&p| self.position[p as usize])
                .unwrap_or(NONE);
            self.parent.push(parent);
        }
        self.slot_column.clear();
        self.slot_column.extend(0..self.bodies as u32);
        self.slot_column.resize(self.slots, NONE);
        for q in 0..self.bodies {
            for k in self.column_start[q]..self.column_start[q + 1] {
                let slot = self.column[k as usize].1;
                self.slot_column[slot as usize] = q as u32;
            }
        }
    }

    /// Each column j's pairs of later bodies, a at or after b in elimination order, contribute `-L_a L_b^T` to the
    /// block at (a, b); listed per target slot in elimination order.
    fn build_contributions(&mut self) {
        self.updates.clear();
        for &j in &self.order {
            let (from, to) = (
                self.column_start[j as usize] as usize,
                self.column_start[j as usize + 1] as usize,
            );
            let column = &self.column[from..to];
            for &(pa, a) in column {
                for &(pb, b) in column {
                    if self.position[pa as usize] < self.position[pb as usize] {
                        continue;
                    }
                    let target = if pa == pb { pa } else { self.slot(pa, pb) };
                    self.updates.push((target, Contribution { a, b }));
                }
            }
        }
        let total = counting_starts(
            &mut self.contribution_start,
            self.slots,
            self.updates.iter().map(|&(target, _)| target as usize),
        );
        self.contribution.clear();
        self.contribution.resize(total, NO_CONTRIBUTION);
        self.fill.clear();
        self.fill
            .extend_from_slice(&self.contribution_start[..self.slots]);
        for &(target, contribution) in &self.updates {
            let at = &mut self.fill[target as usize];
            self.contribution[*at as usize] = contribution;
            *at += 1;
        }
    }

    fn build_rows(&mut self, sides: &[[Side; 2]], counts: &[u8]) {
        let n = sides.len();
        self.row_slot.clear();
        self.row_slot.resize(n, NONE);
        self.later_side.clear();
        self.later_side.resize(n, 0);
        for i in 0..n {
            if let [p, q] = row_sides(sides, counts, i)
                && self.enters[i]
            {
                let q_later = self.position[p.body as usize] < self.position[q.body as usize];
                let (late, early) = if q_later { (q, p) } else { (p, q) };
                self.row_slot[i] = self.slot(late.body, early.body);
                self.later_side[i] = u8::from(q_later);
            }
        }
        let total = counting_starts(
            &mut self.body_rows_start,
            self.bodies,
            (0..n)
                .filter(|&i| self.enters[i])
                .flat_map(|i| row_sides(sides, counts, i).iter().map(|s| s.body as usize)),
        );
        self.body_rows.clear();
        self.body_rows.resize(total, (0, 0));
        self.fill.clear();
        self.fill
            .extend_from_slice(&self.body_rows_start[..self.bodies]);
        for i in (0..n).filter(|&i| self.enters[i]) {
            for (side, s) in row_sides(sides, counts, i).iter().enumerate() {
                let at = &mut self.fill[s.body as usize];
                self.body_rows[*at as usize] = (i as u32, side as u8);
                *at += 1;
            }
        }
        let total = counting_starts(
            &mut self.slot_rows_start,
            self.slots,
            self.row_slot
                .iter()
                .filter(|&&slot| slot != NONE)
                .map(|&slot| slot as usize),
        );
        self.slot_rows.clear();
        self.slot_rows.resize(total, 0);
        self.fill.clear();
        self.fill
            .extend_from_slice(&self.slot_rows_start[..self.slots]);
        for (i, &slot) in self.row_slot.iter().enumerate() {
            if slot != NONE {
                let at = &mut self.fill[slot as usize];
                self.slot_rows[*at as usize] = i as u32;
                *at += 1;
            }
        }
    }

    pub(crate) fn bodies(&self) -> usize {
        self.bodies
    }

    pub(crate) fn slots(&self) -> usize {
        self.slots
    }

    pub(crate) fn can_enter(&self, i: usize) -> bool {
        self.enters[i]
    }

    pub(crate) fn order(&self) -> &[u32] {
        &self.order
    }

    pub(crate) fn parent(&self, body: usize) -> u32 {
        self.parent[body]
    }

    pub(crate) fn slot_column(&self, slot: usize) -> u32 {
        self.slot_column[slot]
    }

    /// The later bodies of `body`'s column and their slots.
    pub(crate) fn column_of(&self, body: usize) -> &[(u32, u32)] {
        &self.column[self.column_start[body] as usize..self.column_start[body + 1] as usize]
    }

    pub(crate) fn contributions(&self, slot: usize) -> &[Contribution] {
        &self.contribution
            [self.contribution_start[slot] as usize..self.contribution_start[slot + 1] as usize]
    }

    /// Row i's off-diagonal slot, when it joins two bodies and can be in the set.
    pub(crate) fn row_slot(&self, i: usize) -> Option<usize> {
        let slot = self.row_slot[i];
        (slot != NONE).then_some(slot as usize)
    }

    /// Which of row i's two sides is on the later body; meaningful where [`Pattern::row_slot`] is some.
    pub(crate) fn later_side(&self, i: usize) -> usize {
        usize::from(self.later_side[i])
    }

    pub(crate) fn body_rows(&self, body: usize) -> &[(u32, u8)] {
        &self.body_rows
            [self.body_rows_start[body] as usize..self.body_rows_start[body + 1] as usize]
    }

    pub(crate) fn slot_rows(&self, slot: usize) -> &[u32] {
        &self.slot_rows
            [self.slot_rows_start[slot] as usize..self.slot_rows_start[slot + 1] as usize]
    }
}

fn insert_sorted(list: &mut Vec<u32>, v: u32) {
    if let Err(at) = list.binary_search(&v) {
        list.insert(at, v);
    }
}

fn remove_sorted(list: &mut Vec<u32>, v: u32) {
    if let Ok(at) = list.binary_search(&v) {
        list.remove(at);
    }
}

/// Fills `starts` (`keys` + 1 values) with each key's first index in a list sorted by key, from the keys of
/// `items`; returns the list's length.
fn counting_starts(
    starts: &mut Vec<u32>,
    keys: usize,
    items: impl Iterator<Item = usize>,
) -> usize {
    starts.clear();
    starts.resize(keys + 1, 0);
    for key in items {
        starts[key + 1] += 1;
    }
    for k in 0..keys {
        starts[k + 1] += starts[k];
    }
    starts[keys] as usize
}

#[cfg(test)]
mod tests;
