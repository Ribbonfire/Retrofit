use super::*;
use crate::test_support::Lcg;

/// Rows with one or two sides on random bodies; K plays no part in the pattern.
struct Rows {
    sides: Vec<[Side; 2]>,
    counts: Vec<u8>,
}

fn side(body: u32) -> Side {
    Side { body, k: [0.0; 6] }
}

fn random_rows(seed: u64, n: usize, bodies: u32) -> Rows {
    let mut rng = Lcg(seed);
    let mut rows = Rows {
        sides: Vec::with_capacity(n),
        counts: Vec::with_capacity(n),
    };
    for _ in 0..n {
        let p = rng.below(bodies);
        if bodies > 1 && rng.below(4) != 0 {
            let q = (p + 1 + rng.below(bodies - 1)) % bodies;
            rows.sides.push([side(p), side(q)]);
            rows.counts.push(2);
        } else {
            rows.sides.push([side(p), side(NONE)]);
            rows.counts.push(1);
        }
    }
    rows
}

/// Every seventh row cannot enter.
fn some_cannot_enter(i: usize) -> bool {
    i % 7 != 3
}

const CASES: [(u64, usize, u32); 5] = [
    (1, 6, 3),
    (2, 40, 12),
    (3, 150, 40),
    (4, 300, 25),
    (5, 60, 60),
];

fn built(rows: &Rows, bodies: u32, can_enter: impl Fn(usize) -> bool) -> Pattern {
    let mut pattern = Pattern::default();
    pattern.build(bodies as usize, &rows.sides, &rows.counts, can_enter);
    pattern
}

fn positions(pattern: &Pattern) -> Vec<usize> {
    let mut position = vec![usize::MAX; pattern.bodies()];
    for (k, &v) in pattern.order().iter().enumerate() {
        position[v as usize] = k;
    }
    position
}

/// Per slot its (later body, column body); a diagonal slot is (body, body).
fn slot_blocks(pattern: &Pattern) -> Vec<(u32, u32)> {
    let mut blocks: Vec<(u32, u32)> = (0..pattern.bodies() as u32).map(|b| (b, b)).collect();
    blocks.resize(pattern.slots(), (NONE, NONE));
    for q in 0..pattern.bodies() {
        for &(p, slot) in pattern.column_of(q) {
            assert_eq!(blocks[slot as usize], (NONE, NONE), "slot {slot} twice");
            blocks[slot as usize] = (p, q as u32);
        }
    }
    assert!(
        blocks.iter().all(|&b| b != (NONE, NONE)),
        "a slot no block names"
    );
    blocks
}

#[test]
fn the_order_is_every_body_once() {
    for (seed, n, bodies) in CASES {
        let pattern = built(&random_rows(seed, n, bodies), bodies, some_cannot_enter);
        let mut order = pattern.order().to_vec();
        order.sort_unstable();
        assert_eq!(order, (0..bodies).collect::<Vec<_>>(), "seed {seed}");
    }
}

/// Each step takes the body of least degree in the graph as fill has left it, ties to the lower body, checked by a
/// replay that counts every degree afresh. Fill can raise a neighbour's degree, so an order built on a stale, lower
/// count would differ from the replay.
#[test]
fn each_body_eliminated_has_the_least_current_degree() {
    for (seed, n, bodies) in CASES {
        let rows = random_rows(seed, n, bodies);
        let pattern = built(&rows, bodies, some_cannot_enter);
        let b = bodies as usize;
        let mut graph = vec![std::collections::BTreeSet::new(); b];
        for (i, (sides, &count)) in rows.sides.iter().zip(&rows.counts).enumerate() {
            if count == 2 && some_cannot_enter(i) {
                let (p, q) = (sides[0].body as usize, sides[1].body as usize);
                graph[p].insert(q);
                graph[q].insert(p);
            }
        }
        let mut alive = vec![true; b];
        let mut expected = Vec::with_capacity(b);
        while let Some(v) = (0..b)
            .filter(|&v| alive[v])
            .min_by_key(|&v| (graph[v].len(), v))
        {
            alive[v] = false;
            expected.push(v as u32);
            let neighbours: Vec<usize> = std::mem::take(&mut graph[v]).into_iter().collect();
            for &u in &neighbours {
                graph[u].remove(&v);
                graph[u].extend(neighbours.iter().copied().filter(|&y| y != u));
            }
        }
        assert_eq!(pattern.order(), expected, "seed {seed}");
    }
}

/// The pattern's columns are exactly the symbolic Cholesky of the graph of rows that can enter, eliminated in the
/// pattern's order: every block of L is in the pattern and no more.
#[test]
fn the_columns_are_the_symbolic_factor_of_the_rows_that_can_enter() {
    for (seed, n, bodies) in CASES {
        let rows = random_rows(seed, n, bodies);
        let pattern = built(&rows, bodies, some_cannot_enter);
        let b = bodies as usize;
        let mut joined = vec![false; b * b];
        for (i, (sides, &count)) in rows.sides.iter().zip(&rows.counts).enumerate() {
            if count == 2 && some_cannot_enter(i) {
                let (p, q) = (sides[0].body as usize, sides[1].body as usize);
                joined[p * b + q] = true;
                joined[q * b + p] = true;
            }
        }
        let position = positions(&pattern);
        for &v in pattern.order() {
            let v = v as usize;
            let later: Vec<usize> = (0..b)
                .filter(|&u| joined[v * b + u] && position[u] > position[v])
                .collect();
            for &x in &later {
                for &y in &later {
                    if x != y {
                        joined[x * b + y] = true;
                    }
                }
            }
            let column: Vec<usize> = pattern
                .column_of(v)
                .iter()
                .map(|&(p, _)| p as usize)
                .collect();
            assert_eq!(column, later, "seed {seed}: column {v}");
        }
        let fill: usize = (0..b).map(|q| pattern.column_of(q).len()).sum();
        assert_eq!(pattern.slots(), b + fill, "seed {seed}");
        slot_blocks(&pattern);
    }
}

#[test]
fn every_later_body_of_a_column_is_an_ancestor_and_the_parent_the_earliest() {
    for (seed, n, bodies) in CASES {
        let pattern = built(&random_rows(seed, n, bodies), bodies, some_cannot_enter);
        let position = positions(&pattern);
        for q in 0..pattern.bodies() {
            let column = pattern.column_of(q);
            let earliest = column
                .iter()
                .map(|&(p, _)| p)
                .min_by_key(|&p| position[p as usize])
                .unwrap_or(NONE);
            assert_eq!(pattern.parent(q), earliest, "seed {seed}: parent of {q}");
            let mut ancestors = Vec::new();
            let mut up = pattern.parent(q);
            while up != NONE {
                ancestors.push(up);
                up = pattern.parent(up as usize);
            }
            for &(p, slot) in column {
                assert!(ancestors.contains(&p), "seed {seed}: {p} above {q}");
                assert_eq!(pattern.slot_column(slot as usize), q as u32);
            }
            assert_eq!(pattern.slot_column(q), q as u32, "diagonal slot");
        }
    }
}

/// Each slot's contributions: every pair of later bodies of every column that holds the slot's two bodies, from
/// earlier columns, in elimination order.
#[test]
fn contributions_come_from_every_earlier_column_in_elimination_order() {
    for (seed, n, bodies) in CASES {
        let pattern = built(&random_rows(seed, n, bodies), bodies, some_cannot_enter);
        let position = positions(&pattern);
        let blocks = slot_blocks(&pattern);
        let mut total = 0;
        for (target, &(row_body, column_body)) in blocks.iter().enumerate() {
            let mut last = None;
            for c in pattern.contributions(target) {
                let ((pa, ja), (pb, jb)) = (blocks[c.a as usize], blocks[c.b as usize]);
                assert_eq!(ja, jb, "seed {seed}: one column");
                assert_eq!(
                    (pa, pb),
                    (row_body, column_body),
                    "seed {seed}: slot {target}"
                );
                assert!(position[ja as usize] < position[column_body as usize]);
                assert!(
                    last.is_none_or(|l| l < position[ja as usize]),
                    "elimination order"
                );
                last = Some(position[ja as usize]);
            }
            // The columns holding both bodies are the ones that must contribute.
            let holding = (0..pattern.bodies())
                .filter(|&j| {
                    let column = pattern.column_of(j);
                    let has = |body| column.iter().any(|&(p, _)| p == body);
                    has(row_body) && has(column_body)
                })
                .count();
            assert_eq!(
                pattern.contributions(target).len(),
                holding,
                "seed {seed}: slot {target}"
            );
            total += holding;
        }
        let pairs: usize = (0..pattern.bodies())
            .map(|j| pattern.column_of(j).len())
            .map(|k| k * (k + 1) / 2)
            .sum();
        assert_eq!(total, pairs, "seed {seed}");
    }
}

#[test]
fn rows_are_listed_per_body_and_per_slot_in_row_order() {
    for (seed, n, bodies) in CASES {
        let rows = random_rows(seed, n, bodies);
        let pattern = built(&rows, bodies, some_cannot_enter);
        let position = positions(&pattern);
        for body in 0..bodies {
            let expected: Vec<(u32, u8)> = (0..n)
                .filter(|&i| some_cannot_enter(i))
                .flat_map(|i| {
                    let sides = &rows.sides[i][..usize::from(rows.counts[i])];
                    sides
                        .iter()
                        .enumerate()
                        .filter(move |(_, s)| s.body == body)
                        .map(move |(s, _)| (i as u32, s as u8))
                })
                .collect();
            assert_eq!(
                pattern.body_rows(body as usize),
                &expected[..],
                "seed {seed}: body {body}"
            );
        }
        for i in 0..n {
            assert_eq!(pattern.can_enter(i), some_cannot_enter(i));
            let slot = pattern.row_slot(i);
            if rows.counts[i] < 2 || !some_cannot_enter(i) {
                assert_eq!(slot, None, "seed {seed}: row {i}");
                continue;
            }
            let slot = slot.expect("a row joining two bodies has a slot");
            let later = pattern.later_side(i);
            let (p, q) = (rows.sides[i][later].body, rows.sides[i][1 - later].body);
            assert!(
                position[p as usize] > position[q as usize],
                "seed {seed}: later side"
            );
            assert!(pattern.column_of(q as usize).contains(&(p, slot as u32)));
            assert!(pattern.slot_rows(slot).contains(&(i as u32)));
        }
        for slot in 0..pattern.slots() {
            let expected: Vec<u32> = (0..n as u32)
                .filter(|&i| pattern.row_slot(i as usize) == Some(slot))
                .collect();
            assert_eq!(
                pattern.slot_rows(slot),
                &expected[..],
                "seed {seed}: slot {slot}"
            );
        }
    }
}

#[test]
fn a_row_that_cannot_enter_adds_no_block() {
    let rows = Rows {
        sides: vec![[side(0), side(1)], [side(1), side(NONE)]],
        counts: vec![2, 1],
    };
    let pattern = built(&rows, 2, |i| i != 0);
    assert_eq!(pattern.slots(), 2);
    assert!(pattern.column_of(0).is_empty() && pattern.column_of(1).is_empty());
    assert_eq!(pattern.row_slot(0), None);
    assert_eq!(pattern.body_rows(0), &[]);
    assert_eq!(pattern.body_rows(1), &[(1, 0)]);
    let joined = built(&rows, 2, |_| true);
    assert_eq!(joined.slots(), 3);
    assert_eq!(joined.row_slot(0), Some(2));
}

#[test]
fn no_bodies_and_no_rows_make_an_empty_pattern() {
    let pattern = built(
        &Rows {
            sides: Vec::new(),
            counts: Vec::new(),
        },
        0,
        |_| true,
    );
    assert_eq!((pattern.bodies(), pattern.slots()), (0, 0));
    assert!(pattern.order().is_empty());
}

#[test]
fn a_pattern_reused_for_a_smaller_problem_matches_a_fresh_one() {
    let (big, small) = (random_rows(4, 300, 25), random_rows(2, 40, 12));
    let fresh = built(&small, 12, some_cannot_enter);
    let mut reused = built(&big, 25, some_cannot_enter);
    reused.build(12, &small.sides, &small.counts, some_cannot_enter);
    assert_eq!(reused.order(), fresh.order());
    assert_eq!(reused.slots(), fresh.slots());
    for body in 0..12 {
        assert_eq!(reused.column_of(body), fresh.column_of(body));
        assert_eq!(reused.parent(body), fresh.parent(body));
        assert_eq!(reused.body_rows(body), fresh.body_rows(body));
    }
    for slot in 0..fresh.slots() {
        let pairs = |p: &Pattern| -> Vec<(u32, u32)> {
            p.contributions(slot).iter().map(|c| (c.a, c.b)).collect()
        };
        assert_eq!(pairs(&reused), pairs(&fresh), "slot {slot}");
        assert_eq!(reused.slot_rows(slot), fresh.slot_rows(slot));
        assert_eq!(reused.slot_column(slot), fresh.slot_column(slot));
    }
    for i in 0..small.sides.len() {
        assert_eq!(reused.row_slot(i), fresh.row_slot(i));
        assert_eq!(reused.later_side(i), fresh.later_side(i));
    }
}
