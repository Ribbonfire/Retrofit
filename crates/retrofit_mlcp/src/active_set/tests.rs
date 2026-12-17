use super::*;
use crate::dense::{Dense, DenseSizeError};
use crate::problem::ProblemError;
use crate::test_support::{
    Lcg, cpu, sparse_spd, upper_ymm_in_use, upper_ymm_in_use_after_a_256_bit_write,
};

const BIG: f32 = f32::MAX;

/// A problem with its own buffers.
struct Case {
    n: usize,
    a: Vec<f32>,
    b: Vec<f32>,
    lo: Vec<f32>,
    hi: Vec<f32>,
    dep: Vec<i32>,
}

impl Case {
    /// Shaped like the game's contact problems: triples of a normal row (`0..BIG`) and two friction rows bound
    /// to it with a coefficient of 0.6, and every seventh row a joint row with no bounds.
    fn contacts(seed: u64, n: usize) -> Self {
        let mut rng = Lcg(seed);
        let a = sparse_spd(&mut rng, n);
        let b: Vec<f32> = (0..n).map(|_| rng.value()).collect();
        let (mut lo, mut hi, mut dep) = (vec![0.0; n], vec![BIG; n], vec![-1; n]);
        let mut normal = None;
        for i in 0..n {
            if i % 7 == 6 {
                (lo[i], hi[i]) = (-BIG, BIG);
            } else if i.is_multiple_of(3) {
                normal = Some(i);
            } else if let Some(normal) = normal {
                (lo[i], hi[i], dep[i]) = (-0.6, 0.6, normal as i32);
            }
        }
        Self {
            n,
            a,
            b,
            lo,
            hi,
            dep,
        }
    }

    /// The rows without a limit dependency as a problem of their own, and each kept row's position in it.
    fn without_friction(&self) -> (Self, Vec<usize>) {
        let keep: Vec<usize> = (0..self.n).filter(|&i| self.dep[i] < 0).collect();
        let mut position = vec![usize::MAX; self.n];
        for (p, &i) in keep.iter().enumerate() {
            position[i] = p;
        }
        let pick = |v: &[f32]| keep.iter().map(|&i| v[i]).collect::<Vec<_>>();
        let case = Self {
            n: keep.len(),
            a: keep
                .iter()
                .flat_map(|&i| keep.iter().map(move |&j| (i, j)))
                .map(|(i, j)| self.a[i * self.n + j])
                .collect(),
            b: pick(&self.b),
            lo: pick(&self.lo),
            hi: pick(&self.hi),
            dep: vec![-1; keep.len()],
        };
        (case, position)
    }

    fn problem(&self) -> Problem<'_> {
        Problem::new(&self.b, &self.lo, &self.hi, &self.dep).unwrap()
    }

    fn solve(&self, solver: &mut Solver) -> Result<Vec<f32>, SolveError> {
        let mut matrix = Dense::new(cpu(), self.n, &self.a).unwrap();
        let mut answer = vec![f32::NAN; self.n];
        solver.solve(&mut matrix, &self.problem(), &mut answer)?;
        Ok(answer)
    }
}

/// The box LCP's conditions on the f32 answer, against stage 2's bounds: inside the bounds, and w = A x - b
/// zero inside, >= 0 at lo, <= 0 at hi. The slack covers the answer's rounding to f32.
fn assert_lcp(case: &Case, x: &[f32], lo: &[f64], hi: &[f64]) {
    let n = case.n;
    for i in 0..n {
        let terms = (0..n).map(|j| f64::from(case.a[i * n + j]) * f64::from(x[j]));
        let w: f64 = terms.clone().sum::<f64>() - f64::from(case.b[i]);
        let slack = 1e-5 * (terms.map(f64::abs).sum::<f64>() + f64::from(case.b[i]).abs() + 1.0);
        let xi = f64::from(x[i]);
        let near = |bound: f64| (xi - bound).abs() <= 1e-6 * (1.0 + bound.abs());
        assert!(
            xi >= lo[i] - 1e-6 * (1.0 + lo[i].abs()) && xi <= hi[i] + 1e-6 * (1.0 + hi[i].abs()),
            "row {i}: x {xi} outside {}..{}",
            lo[i],
            hi[i]
        );
        match (near(lo[i]), near(hi[i])) {
            (true, true) => {}
            (true, false) => assert!(w >= -slack, "row {i} at lo with w {w}"),
            (false, true) => assert!(w <= slack, "row {i} at hi with w {w}"),
            (false, false) => assert!(w.abs() <= slack, "row {i} inside with w {w}"),
        }
    }
}

#[test]
fn contact_problems_meet_the_lcp_conditions_with_friction_bounds_from_their_normals() {
    let mut solver = Solver::new(cpu());
    for (seed, n) in [(71, 30), (72, 90), (73, 200), (74, 301)] {
        let case = Case::contacts(seed, n);
        let x = case.solve(&mut solver).unwrap();
        let (lo, hi) = solver.stage2_bounds();
        // Friction bounds come from stage 1, which solves the other rows with friction off: the same problem
        // as these rows alone.
        let (stage1, position) = case.without_friction();
        let x1 = stage1.solve(&mut Solver::new(cpu())).unwrap();
        for i in 0..n {
            if let Some(normal) = case.problem().dependency(i) {
                let scale = (0.6 * f64::from(x1[position[normal]])).abs();
                assert!(
                    (hi[i] - scale).abs() <= 1e-6 * (1.0 + scale) && lo[i] == -hi[i],
                    "seed {seed}: friction row {i} bounds {}..{} for stage 1's normal {}",
                    lo[i],
                    hi[i],
                    x1[position[normal]]
                );
            }
        }
        assert_lcp(&case, &x, lo, hi);
        assert!(solver.iterations() > 0, "seed {seed}: no pivoting needed");
    }
}

#[test]
fn the_ymm_probe_sees_a_256_bit_write() {
    assert!(upper_ymm_in_use_after_a_256_bit_write());
}

// The caller is the game's legacy SSE code, which pays on every instruction while the upper YMM halves are in
// use: solves that returned with them dirty cost its collision code ~4 % of the tick.
#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "a debug build's `run` returns with the halves clear even without the guard (checked with a hand mutant): \
              run it with --release"
)]
fn a_solve_returns_with_the_upper_ymm_halves_clear_whether_it_answers_or_refuses() {
    let answered = Case::contacts(75, 120);
    let mut refused = Case::contacts(76, 30);
    refused.a[0] = -1.0;
    let mut solver = Solver::new(cpu());
    for (case, should_answer) in [(&answered, true), (&refused, false)] {
        let mut matrix = Dense::new(cpu(), case.n, &case.a).unwrap();
        let mut answer = vec![f32::NAN; case.n];
        let solved = solver.solve(&mut matrix, &case.problem(), &mut answer);
        let in_use = upper_ymm_in_use();
        assert_eq!(solved.is_ok(), should_answer, "{solved:?}");
        assert!(
            !in_use,
            "the solve returned with the upper YMM halves in use ({solved:?})"
        );
    }
}

#[test]
fn rows_without_bounds_solve_a_x_equals_b() {
    let mut case = Case::contacts(81, 60);
    case.lo.fill(-BIG);
    case.hi.fill(BIG);
    case.dep.fill(-1);
    let mut solver = Solver::new(cpu());
    let x = case.solve(&mut solver).unwrap();
    let (lo, hi) = solver.stage2_bounds();
    assert_lcp(&case, &x, lo, hi);
}

#[test]
fn an_infinite_b_pins_the_row_at_its_bound() {
    let mut case = Case::contacts(82, 30);
    (case.b[4], case.lo[4], case.hi[4], case.dep[4]) = (f32::INFINITY, -1.0, 2.0, -1);
    (case.b[10], case.lo[10], case.hi[10], case.dep[10]) = (f32::NEG_INFINITY, -1.0, 2.0, -1);
    let x = case.solve(&mut Solver::new(cpu())).unwrap();
    assert_eq!((x[4], x[10]), (2.0, -1.0));
}

#[test]
fn an_answer_past_f32_is_refused_and_the_buffer_kept() {
    let (a, b, lo, hi, dep) = (
        [1e-30f32],
        [1e10f32],
        [f32::NEG_INFINITY],
        [f32::INFINITY],
        [-1],
    );
    let mut matrix = Dense::new(cpu(), 1, &a).unwrap();
    let problem = Problem::new(&b, &lo, &hi, &dep).unwrap();
    let mut answer = [7.0];
    let result = Solver::new(cpu()).solve(&mut matrix, &problem, &mut answer);
    assert_eq!(result, Err(SolveError::NonFinite));
    assert_eq!(answer, [7.0]);
}

#[test]
fn a_matrix_that_is_not_positive_definite_is_refused() {
    let (a, b, lo, hi, dep) = ([-1.0f32], [1.0f32], [-BIG], [BIG], [-1]);
    let mut matrix = Dense::new(cpu(), 1, &a).unwrap();
    let problem = Problem::new(&b, &lo, &hi, &dep).unwrap();
    let mut answer = [7.0];
    let result = Solver::new(cpu()).solve(&mut matrix, &problem, &mut answer);
    assert_eq!(result, Err(SolveError::NotPositive));
    assert_eq!(answer, [7.0]);
}

#[test]
fn sizes_that_disagree_are_refused() {
    let case = Case::contacts(83, 6);
    let mut matrix = Dense::new(cpu(), 6, &case.a).unwrap();
    let mut short = [0.0; 5];
    let result = Solver::new(cpu()).solve(&mut matrix, &case.problem(), &mut short);
    assert_eq!(
        result,
        Err(SolveError::SizeMismatch {
            matrix: 6,
            problem: 6,
            answer: 5
        })
    );
    let smaller = Dense::new(cpu(), 2, &case.a[..4]).unwrap();
    let mut answer = [0.0; 6];
    let result = Solver::new(cpu()).solve(&mut { smaller }, &case.problem(), &mut answer);
    assert_eq!(
        result,
        Err(SolveError::SizeMismatch {
            matrix: 2,
            problem: 6,
            answer: 6
        })
    );
}

#[test]
fn a_larger_problem_grows_the_solver_without_changing_the_answer() {
    let case = Case::contacts(84, 70);
    let mut small = Solver::with_capacity(cpu(), 8).unwrap();
    let grown = case.solve(&mut small).unwrap();
    assert_eq!(small.capacity(), 128);
    let reference = case.solve(&mut Solver::new(cpu())).unwrap();
    assert_eq!(bits(&grown), bits(&reference));
}

#[test]
fn an_answer_does_not_depend_on_earlier_solves() {
    let (first, second) = (Case::contacts(85, 120), Case::contacts(86, 40));
    let mut solver = Solver::new(cpu());
    let before = first.solve(&mut solver).unwrap();
    let _ = second.solve(&mut solver).unwrap();
    let after = first.solve(&mut solver).unwrap();
    assert_eq!(bits(&before), bits(&after));
}

#[test]
fn malformed_inputs_are_refused() {
    let v = [0.0f32; 3];
    assert_eq!(
        Problem::new(&v, &v[..2], &v, &[-1; 3]).err(),
        Some(ProblemError::LengthMismatch {
            b: 3,
            lo: 2,
            hi: 3,
            dep: 3
        })
    );
    assert_eq!(
        Problem::new(&v, &v, &v, &[-1, 3, 0]).err(),
        Some(ProblemError::BadDependency {
            row: 1,
            dependency: 3
        })
    );
    assert!(Problem::new(&v, &v, &v, &[-7, 2, 0]).is_ok());
    assert_eq!(
        Dense::new(cpu(), 2, &v).err(),
        Some(DenseSizeError { n: 2, len: 3 })
    );
    assert!(Dense::new(cpu(), usize::MAX, &v).is_err());
}

// After a blow-up the game can hand over NaN; it must come back as an error, never as an answer.
#[test]
fn a_nan_in_b_is_refused_and_the_buffer_kept() {
    // Row 0 is a normal row (0..BIG), row 6 a joint row with no bounds.
    for row in [0, 6] {
        let mut case = Case::contacts(87, 30);
        case.b[row] = f32::NAN;
        let mut matrix = Dense::new(cpu(), case.n, &case.a).unwrap();
        let mut answer = [7.0; 30];
        let result = Solver::new(cpu()).solve(&mut matrix, &case.problem(), &mut answer);
        assert_eq!(result, Err(SolveError::NonFinite), "NaN in b[{row}]");
        assert_eq!(answer, [7.0; 30]);
    }
}

#[test]
fn a_nan_in_a_is_refused_and_the_buffer_kept() {
    let mut case = Case::contacts(88, 30);
    case.lo.fill(-BIG);
    case.hi.fill(BIG);
    case.dep.fill(-1);
    (case.a[2 * 30 + 5], case.a[5 * 30 + 2]) = (f32::NAN, f32::NAN);
    let mut matrix = Dense::new(cpu(), case.n, &case.a).unwrap();
    let mut answer = [7.0; 30];
    let result = Solver::new(cpu()).solve(&mut matrix, &case.problem(), &mut answer);
    assert_eq!(result, Err(SolveError::NotPositive));
    assert_eq!(answer, [7.0; 30]);
}

#[test]
fn an_empty_problem_has_an_empty_answer() {
    let mut matrix = Dense::new(cpu(), 0, &[]).unwrap();
    let problem = Problem::new(&[], &[], &[], &[]).unwrap();
    let result = Solver::new(cpu()).solve(&mut matrix, &problem, &mut []);
    assert_eq!(result, Ok(()));
}

#[test]
fn a_solver_too_large_for_memory_is_refused() {
    assert!(Solver::with_capacity(cpu(), 1 << 40).is_err());
}

fn bits(values: &[f32]) -> Vec<u32> {
    values.iter().map(|v| v.to_bits()).collect()
}
