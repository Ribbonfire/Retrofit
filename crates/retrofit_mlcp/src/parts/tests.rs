use super::*;
use crate::jform::{GAME_CFM, JROW};
use crate::test_support::{Lcg, cpu};

/// A J-form with random rows: each body has its own inverse mass, a side with no body holds zero rows, so A is
/// J M^-1 J^T + cfm I, positive definite for any cfm > 0.
struct Case {
    n: usize,
    j: Vec<f32>,
    jinvm: Vec<f32>,
    blocks: Vec<Block>,
    bodies: usize,
    b: Vec<f32>,
    lo: Vec<f32>,
    hi: Vec<f32>,
    dep: Vec<i32>,
}

impl Case {
    /// Three-row contact blocks between the given body pairs: a normal row and two friction rows bound to it.
    fn new(rng: &mut Lcg, pairs: &[(i32, i32)], bodies: usize) -> Self {
        let n = 3 * pairs.len();
        let (mut j, mut jinvm) = (vec![0.0; 2 * n * JROW], vec![0.0; 2 * n * JROW]);
        let mut blocks = Vec::new();
        let (mut b, mut lo, mut hi, mut dep) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (c, &(body_a, body_b)) in pairs.iter().enumerate() {
            let row = 3 * c;
            blocks.push(Block {
                row: row as u32,
                rows: 3,
                body_a,
                body_b,
            });
            for (side, body) in [body_a, body_b].into_iter().enumerate() {
                let Ok(body) = usize::try_from(body) else {
                    continue;
                };
                let inverse_mass = 0.25 + (body % 7) as f32 / 4.0;
                for r in 0..3 {
                    let at = (2 * row + side * 3 + r) * JROW;
                    for lane in [0, 1, 2, 4, 5, 6] {
                        let value = rng.value();
                        j[at + lane] = value;
                        jinvm[at + lane] = value * inverse_mass;
                    }
                }
            }
            for r in 0..3 {
                b.push(rng.value());
                if r == 0 {
                    lo.push(0.0);
                    hi.push(f32::MAX);
                    dep.push(-1);
                } else {
                    lo.push(-0.5);
                    hi.push(0.5);
                    dep.push(row as i32);
                }
            }
        }
        Self {
            n,
            j,
            jinvm,
            blocks,
            bodies,
            b,
            lo,
            hi,
            dep,
        }
    }

    fn form(&self) -> JForm<'_> {
        JForm::new(self.n, &self.j, &self.jinvm, &self.blocks, self.bodies).expect("a valid J-form")
    }

    fn problem(&self) -> Problem<'_> {
        Problem::new(&self.b, &self.lo, &self.hi, &self.dep).expect("valid vectors")
    }

    fn whole(&self, solver: &mut Solver) -> Vec<f32> {
        let mut scratch = JScratch::default();
        let mut matrix = scratch.matrix(self.form(), GAME_CFM);
        let mut x = vec![0.0; self.n];
        solver
            .solve(&mut matrix, &self.problem(), &mut x)
            .expect("the whole problem solves");
        x
    }

    fn split(&self, solver: &mut Solver, parts: &mut Parts) -> Split {
        parts.solve(solver, &self.form(), GAME_CFM, &self.problem())
    }
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

/// Pairs inside bodies `first..first + count`, each body joined to the next so the group is one part.
fn chain(first: i32, count: i32) -> Vec<(i32, i32)> {
    (first..first + count - 1).map(|a| (a, a + 1)).collect()
}

#[test]
fn two_builds_in_one_call_are_two_parts_answered_as_the_whole() {
    let mut solver = Solver::new(cpu());
    let mut parts = Parts::default();
    for seed in 1..=8 {
        let mut rng = Lcg(seed);
        // The two builds' blocks interleave, as the game's island lists them.
        let (left, right) = (chain(0, 6), chain(6, 6));
        let pairs: Vec<_> = left
            .iter()
            .zip(&right)
            .flat_map(|(&l, &r)| [l, r])
            .collect();
        let case = Case::new(&mut rng, &pairs, 12);
        let whole = case.whole(&mut solver);
        assert_eq!(
            case.split(&mut solver, &mut parts),
            Split::Answered { parts: 2 },
            "seed {seed}"
        );
        assert_eq!(bits(parts.answer()), bits(&whole), "seed {seed}");
    }
}

#[test]
fn a_connected_problem_is_one_part() {
    let mut rng = Lcg(3);
    let case = Case::new(&mut rng, &chain(0, 9), 9);
    let (mut solver, mut parts) = (Solver::new(cpu()), Parts::default());
    assert_eq!(case.split(&mut solver, &mut parts), Split::OnePart);
}

#[test]
fn a_block_without_bodies_is_a_part_of_its_own() {
    let mut rng = Lcg(5);
    let pairs = [(0, 1), (-1, -1), (1, 2), (-1, -1)];
    let case = Case::new(&mut rng, &pairs, 3);
    let mut solver = Solver::new(cpu());
    let whole = case.whole(&mut solver);
    let mut parts = Parts::default();
    assert_eq!(
        case.split(&mut solver, &mut parts),
        Split::Answered { parts: 3 }
    );
    assert_eq!(bits(parts.answer()), bits(&whole));
}

#[test]
fn a_one_body_block_belongs_to_its_body_s_part() {
    let mut rng = Lcg(7);
    // Body 2 sits in the first group through (1, 2); the one-body blocks on either side name it.
    let pairs = [(0, 1), (3, 4), (2, -1), (1, 2), (-1, 4), (-1, 2)];
    let case = Case::new(&mut rng, &pairs, 5);
    let mut solver = Solver::new(cpu());
    let whole = case.whole(&mut solver);
    let mut parts = Parts::default();
    assert_eq!(
        case.split(&mut solver, &mut parts),
        Split::Answered { parts: 2 }
    );
    assert_eq!(bits(parts.answer()), bits(&whole));
    assert_eq!(parts.part_of_block, [0, 1, 0, 0, 1, 0]);
}

#[test]
fn a_dependency_across_parts_leaves_the_problem_whole() {
    let mut rng = Lcg(9);
    let mut case = Case::new(&mut rng, &[(0, 1), (2, 3)], 4);
    // Row 4 is the second block's first friction row; bind it to the first block's normal row.
    case.dep[4] = 0;
    let (mut solver, mut parts) = (Solver::new(cpu()), Parts::default());
    assert_eq!(
        case.split(&mut solver, &mut parts),
        Split::CrossingDependency
    );
}

#[test]
fn a_dependency_on_another_block_of_its_part_is_renumbered_inside_the_part() {
    let mut rng = Lcg(19);
    // Blocks 0 and 2 are the first part, blocks 1 and 3 the second.
    let mut case = Case::new(&mut rng, &[(0, 1), (2, 3), (1, 0), (3, 2)], 4);
    // A friction row of block 2 bound to block 0's normal row, and one of block 3 to block 1's.
    case.dep[7] = 0;
    case.dep[10] = 3;
    let mut solver = Solver::new(cpu());
    let whole = case.whole(&mut solver);
    let mut parts = Parts::default();
    assert_eq!(
        case.split(&mut solver, &mut parts),
        Split::Answered { parts: 2 }
    );
    assert_eq!(bits(parts.answer()), bits(&whole));
    // The second part, gathered last: rows 3, 4, 5, 9, 10, 11 of the whole.
    assert_eq!(parts.dep, [-1, 0, 0, -1, 0, 3]);
}

#[test]
fn the_relative_difference_is_per_part_over_the_larger_side() {
    let mut rng = Lcg(21);
    let case = Case::new(&mut rng, &[(0, 1), (2, 3)], 4);
    let (mut solver, mut parts) = (Solver::new(cpu()), Parts::default());
    assert_eq!(
        case.split(&mut solver, &mut parts),
        Split::Answered { parts: 2 }
    );
    let mut difference = |answer: [f32; 6], whole: [f32; 6]| {
        parts.answer = answer.to_vec();
        parts.relative_difference(&whole)
    };
    // The second part is off by half its own scale; over the whole call it would be 1 in 100.
    assert_eq!(
        difference(
            [100.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            [100.0, 0.0, 0.0, 2.0, 0.0, 0.0]
        ),
        0.5
    );
    // The larger magnitude on either side is the scale.
    assert_eq!(
        difference(
            [2.0, -4.0, 0.0, 0.0, 0.0, 0.0],
            [2.0, -3.0, 0.0, 0.0, 0.0, 0.0]
        ),
        0.25
    );
    assert_eq!(
        difference(
            [2.0, -3.0, 0.0, 0.0, 0.0, 0.0],
            [2.0, -4.0, 0.0, 0.0, 0.0, 0.0]
        ),
        0.25
    );
    assert_eq!(difference([0.0; 6], [-0.0; 6]), 0.0);
    for odd in [f32::NAN, f32::INFINITY] {
        let mut whole = [1.0; 6];
        whole[4] = odd;
        assert_eq!(difference([1.0; 6], whole), f64::INFINITY, "{odd}");
        assert_eq!(difference(whole, [1.0; 6]), f64::INFINITY, "{odd}");
    }
    parts.answer = vec![1.0; 6];
    assert_eq!(parts.relative_difference(&[1.0; 5]), f64::INFINITY);
}

#[test]
fn a_part_that_fails_answers_nothing() {
    let mut rng = Lcg(11);
    let mut case = Case::new(&mut rng, &[(0, 1), (2, 3)], 4);
    let (mut solver, mut parts) = (Solver::new(cpu()), Parts::default());
    // Without the cfm, a part whose rows are zero has a zero A. A positive b on its normal row starts that row at its
    // upper bound (b / A_ii is infinite), so stage 2 frees its friction rows, whose pivot is zero.
    let second = 2 * 3 * JROW;
    case.j[second..].fill(0.0);
    case.jinvm[second..].fill(0.0);
    case.b[3] = 0.4;
    let outcome = parts.solve(&mut solver, &case.form(), 0.0, &case.problem());
    assert_eq!(outcome, Split::Failed(SolveError::NotPositive));
}

#[test]
fn bodies_far_up_the_pool_are_renumbered_inside_a_part() {
    let mut rng = Lcg(13);
    let pool = 100_000;
    let pairs = [(99_998, 99_999), (5, 6), (99_999, 40_000), (6, 7)];
    let case = Case::new(&mut rng, &pairs, pool);
    let mut solver = Solver::new(cpu());
    let whole = case.whole(&mut solver);
    let mut parts = Parts::default();
    assert_eq!(
        case.split(&mut solver, &mut parts),
        Split::Answered { parts: 2 }
    );
    assert_eq!(bits(parts.answer()), bits(&whole));
    assert!(
        parts.local_body.iter().all(|&id| id == -1),
        "every local id is reset after its part"
    );
}

#[test]
fn a_problem_of_another_size_is_refused() {
    let mut rng = Lcg(15);
    let case = Case::new(&mut rng, &[(0, 1), (2, 3)], 4);
    let (mut solver, mut parts) = (Solver::new(cpu()), Parts::default());
    let short = Problem::new(&case.b[..3], &case.lo[..3], &case.hi[..3], &case.dep[..3])
        .expect("valid vectors");
    assert_eq!(
        parts.solve(&mut solver, &case.form(), GAME_CFM, &short),
        Split::Failed(SolveError::SizeMismatch {
            matrix: 6,
            problem: 3,
            answer: 6
        })
    );
}

#[test]
fn many_small_parts_each_keep_their_rows() {
    let mut rng = Lcg(17);
    // Twenty two-body builds, listed round-robin so that every part's blocks are spread over the call.
    let pairs: Vec<_> = (0..3)
        .flat_map(|_| (0..20).map(|build| (2 * build, 2 * build + 1)))
        .collect();
    let case = Case::new(&mut rng, &pairs, 40);
    let mut solver = Solver::new(cpu());
    let whole = case.whole(&mut solver);
    let mut parts = Parts::default();
    assert_eq!(
        case.split(&mut solver, &mut parts),
        Split::Answered { parts: 20 }
    );
    assert_eq!(bits(parts.answer()), bits(&whole));
}
