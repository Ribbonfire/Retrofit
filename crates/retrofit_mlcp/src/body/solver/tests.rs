use super::*;
use crate::active_set::Solver;
use crate::agreement::Agreement;
use crate::jform::{Block, GAME_CFM, JROW, JScratch};
use crate::test_support::{Lcg, RandomJForm, Vectors, cpu, upper_ymm_in_use};

/// One island of a mass explosion in the game (400 propane tanks set off together, n = 438): the J-form call as
/// the game handed it to the solver, with the game's own answer. Its stage 2 needs 212 iterations in body space,
/// past the dense solver's budget of 100.
///
/// `testdata/blast-438.bin` is little-endian: b"VSRB", u32 n, blocks, bodies; f32 b, lo, hi (n each); i32
/// dependency (n); f32 J and JinvM (2 n JROW each); i32 blocks (row, rows, body_a, body_b each); f32 the game's
/// answer (n). Nothing follows.
struct Blast {
    n: usize,
    b: Vec<f32>,
    lo: Vec<f32>,
    hi: Vec<f32>,
    dep: Vec<i32>,
    j: Vec<f32>,
    jinvm: Vec<f32>,
    blocks: Vec<Block>,
    bodies: usize,
    game_x: Vec<f32>,
}

impl Blast {
    fn load() -> Self {
        let data = include_bytes!("../../../testdata/blast-438.bin");
        assert_eq!(&data[..4], b"VSRB");
        let (chunks, rest) = data[4..].as_chunks::<4>();
        assert!(rest.is_empty(), "the fixture is not whole words");
        let mut words = chunks.iter().copied();
        let mut u32s = |count: usize| -> Vec<u32> {
            words.by_ref().take(count).map(u32::from_le_bytes).collect()
        };
        let header = u32s(3);
        let (n, block_count, bodies) = (header[0] as usize, header[1] as usize, header[2] as usize);
        let f32s = |bits: Vec<u32>| -> Vec<f32> { bits.into_iter().map(f32::from_bits).collect() };
        let i32s = |bits: Vec<u32>| -> Vec<i32> { bits.into_iter().map(|v| v as i32).collect() };
        let b = f32s(u32s(n));
        let lo = f32s(u32s(n));
        let hi = f32s(u32s(n));
        let dep = i32s(u32s(n));
        let j = f32s(u32s(2 * n * JROW));
        let jinvm = f32s(u32s(2 * n * JROW));
        let blocks = i32s(u32s(4 * block_count))
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[row, rows, body_a, body_b]| Block {
                row: row as u32,
                rows: rows as u32,
                body_a,
                body_b,
            })
            .collect();
        let game_x = f32s(u32s(n));
        assert_eq!(game_x.len(), n, "the fixture is cut short");
        assert!(
            u32s(1).is_empty(),
            "the fixture runs past the game's answer"
        );
        Self {
            n,
            b,
            lo,
            hi,
            dep,
            j,
            jinvm,
            blocks,
            bodies,
            game_x,
        }
    }

    fn form(&self) -> JForm<'_> {
        JForm::new(self.n, &self.j, &self.jinvm, &self.blocks, self.bodies).unwrap()
    }

    fn problem(&self) -> Problem<'_> {
        Problem::new(&self.b, &self.lo, &self.hi, &self.dep).unwrap()
    }
}

const CASES: [(u64, usize, u32); 5] = [
    (1, 3, 2),
    (2, 40, 6),
    (3, 120, 20),
    (5, 90, 90),
    (6, 60, 30),
];

/// Contact-like vectors: rows in triples, a normal row (0..MAX) and two friction rows bound to it; every fifth
/// normal row with an infinite b, so it stays pinned at a bound and out of the pattern.
fn contacts(seed: u64, n: usize) -> Vectors {
    let mut rng = Lcg(seed);
    let normal = |i: usize| i.is_multiple_of(3);
    let mut vectors = Vectors {
        b: (0..n).map(|_| rng.value() * 3.0).collect(),
        lo: (0..n).map(|i| if normal(i) { 0.0 } else { -0.6 }).collect(),
        hi: (0..n)
            .map(|i| if normal(i) { f32::MAX } else { 0.6 })
            .collect(),
        dep: (0..n)
            .map(|i| if normal(i) { -1 } else { (i - i % 3) as i32 })
            .collect(),
    };
    for i in (0..n).step_by(15) {
        vectors.b[i] = if i % 2 == 0 {
            f32::INFINITY
        } else {
            f32::NEG_INFINITY
        };
        vectors.hi[i] = 2.5;
    }
    vectors
}

fn body_answer(solver: &mut BodySolver, case: &RandomJForm, vectors: &Vectors) -> Vec<f32> {
    let mut answer = vec![f32::NAN; case.n];
    solver
        .solve(&case.form(), &vectors.problem(), GAME_CFM, &mut answer)
        .unwrap();
    answer
}

fn bits(values: &[f32]) -> Vec<u32> {
    values.iter().map(|v| v.to_bits()).collect()
}

/// The body path's answer against the dense path's on the same J-form, by [`Agreement`].
#[test]
fn the_body_path_agrees_with_the_dense_path() {
    for (seed, constraints, bodies) in CASES {
        let case = RandomJForm::new(seed, constraints, bodies);
        let vectors = contacts(seed ^ 0xb0d1, case.n);
        let mut scratch = JScratch::default();
        let mut dense = Solver::new(cpu());
        let mut expected = vec![0.0; case.n];
        dense
            .solve(
                &mut scratch.matrix(case.form(), GAME_CFM),
                &vectors.problem(),
                &mut expected,
            )
            .unwrap();
        let mut solver = BodySolver::new(cpu());
        let ours = body_answer(&mut solver, &case, &vectors);
        let (lo, hi) = solver.stage2_bounds();
        let agreement = Agreement::measure(&vectors.b, &ours, &expected, lo, hi);
        assert!(
            agreement.matches(),
            "seed {seed}: rel {} same state {}",
            agreement.rel,
            agreement.same_state
        );
        assert!(solver.iterations() > 0 || case.n < 10, "seed {seed}");
    }
}

/// x inside its stage-2 bounds, and w = A x - b zero inside them, non-negative at lo, non-positive at hi, with A
/// formed by the body form itself.
#[test]
fn the_answer_meets_the_lcp_conditions() {
    for (seed, constraints, bodies) in CASES {
        let case = RandomJForm::new(seed, constraints, bodies);
        let vectors = contacts(seed ^ 0x1c9, case.n);
        let mut solver = BodySolver::new(cpu());
        let answer = body_answer(&mut solver, &case, &vectors);
        let (lo, hi) = solver.stage2_bounds();
        let mut form = BodyForm::default();
        form.build(&case.form(), &vectors.problem(), GAME_CFM)
            .unwrap();
        let x: Vec<f64> = answer.iter().map(|&v| f64::from(v)).collect();
        form.prepare(&x);
        let largest = x.iter().fold(1.0, |m: f64, v| m.max(v.abs()));
        let tol = 1e-4 * largest;
        for i in 0..case.n {
            let b = f64::from(vectors.b[i]);
            assert!(
                x[i] >= lo[i] - tol && x[i] <= hi[i] + tol,
                "seed {seed}: x[{i}] = {} outside {}..{}",
                x[i],
                lo[i],
                hi[i]
            );
            if b.is_infinite() {
                continue;
            }
            let w = form.row_dot(i, &x) - b;
            let scale = tol * (1.0 + b.abs());
            let bounds = format!(
                "seed {seed}: w[{i}] = {w}, x {} in {}..{}",
                x[i], lo[i], hi[i]
            );
            match (x[i] <= lo[i] + tol, x[i] >= hi[i] - tol) {
                // Only a friction row's box closes, when its normal row is zero; w is free there.
                (true, true) => assert!(vectors.dep[i] >= 0, "{bounds}: closed"),
                (true, false) => assert!(w >= -scale, "{bounds}: at lo"),
                (false, true) => assert!(w <= scale, "{bounds}: at hi"),
                (false, false) => assert!(w.abs() <= scale, "{bounds}: inside"),
            }
        }
    }
}

/// The body-space solve runs past the dense budget and answers the explosion's island within 1e-4 of the game's
/// own answer (2.1e-5 as measured). Held to 100 iterations it ends in no-convergence.
#[test]
fn a_blast_island_past_the_dense_budget_is_answered_in_body_space() {
    let blast = Blast::load();
    let mut solver = BodySolver::new(cpu());
    let mut answer = vec![f32::NAN; blast.n];
    solver
        .solve(&blast.form(), &blast.problem(), GAME_CFM, &mut answer)
        .unwrap();
    assert!(
        solver.iterations() > 100,
        "{} iterations",
        solver.iterations()
    );
    let largest = blast.game_x.iter().fold(1.0, |m: f32, v| m.max(v.abs()));
    let rel = answer
        .iter()
        .zip(&blast.game_x)
        .fold(0.0, |m: f32, (ours, game)| m.max((ours - game).abs()))
        / largest;
    assert!(rel <= 1e-4, "rel {rel} to the game's answer");
    let hash = bits(&answer).iter().fold(0_u64, |hash, v| {
        (hash ^ u64::from(*v)).wrapping_mul(0x0100_0000_01b3)
    });
    assert_eq!(hash, 0xa581_f682_3458_7288, "the answer's bits changed");
}

/// A stage stops at the budget its solver was given. Held to the dense budget of 100, the body-space solve of the
/// same island ends in no-convergence and leaves the answer untouched.
#[test]
fn a_body_space_stage_stops_at_its_budget() {
    let blast = Blast::load();
    let mut solver = BodySolver {
        rules: ActiveSet::with_capacity(START_CAPACITY, 100),
        ..BodySolver::new(cpu())
    };
    let mut answer = vec![f32::NAN; blast.n];
    let solved = solver.solve(&blast.form(), &blast.problem(), GAME_CFM, &mut answer);
    assert_eq!(
        solved,
        Err(BodySolveError::Solve(SolveError::NoConvergence))
    );
    assert!(answer.iter().all(|v| v.is_nan()), "the answer was written");
}

/// The dense solver keeps its 100 iterations per stage: on the same island it gives up rather than refactor for
/// seconds.
#[test]
fn the_dense_solver_gives_up_on_the_blast_island_within_its_budget() {
    let blast = Blast::load();
    let mut scratch = JScratch::default();
    let mut answer = vec![f32::NAN; blast.n];
    let solved = Solver::new(cpu()).solve(
        &mut scratch.matrix(blast.form(), GAME_CFM),
        &blast.problem(),
        &mut answer,
    );
    assert_eq!(solved, Err(SolveError::NoConvergence));
    assert!(
        answer.iter().all(|v| v.is_nan()),
        "the answer buffer was written"
    );
}

#[test]
fn a_solver_reused_across_problems_answers_as_a_fresh_one() {
    let (big, small) = (RandomJForm::new(3, 120, 20), RandomJForm::new(6, 60, 30));
    let (big_vectors, small_vectors) = (contacts(51, big.n), contacts(52, small.n));
    let mut reused = BodySolver::new(cpu());
    body_answer(&mut reused, &big, &big_vectors);
    let again = body_answer(&mut reused, &small, &small_vectors);
    let fresh = body_answer(&mut BodySolver::new(cpu()), &small, &small_vectors);
    assert_eq!(bits(&again), bits(&fresh));
}

#[test]
fn a_form_error_is_handed_back_and_the_answer_kept() {
    let case = RandomJForm::new(2, 40, 6);
    let vectors = contacts(53, case.n);
    let mut solver = BodySolver::new(cpu());
    body_answer(&mut solver, &case, &vectors);
    assert!(solver.iterations() > 0);
    let mut answer = vec![7.0; case.n];
    let short = Vectors::free(case.n - 1);
    assert_eq!(
        solver.solve(&case.form(), &short.problem(), GAME_CFM, &mut answer),
        Err(BodySolveError::Form(BodyFormError::SizeMismatch {
            form: case.n,
            problem: case.n - 1
        }))
    );
    assert_eq!(solver.iterations(), 0, "a failed solve ran no iterations");
    assert_eq!(
        solver.solve(&case.form(), &vectors.problem(), 0.0, &mut answer),
        Err(BodySolveError::Form(BodyFormError::CfmNotPositive))
    );
    assert!(answer.iter().all(|&v| v == 7.0), "the answer is kept");
}

#[test]
fn an_answer_buffer_of_another_size_is_refused() {
    let case = RandomJForm::new(2, 40, 6);
    let vectors = contacts(54, case.n);
    let mut answer = vec![7.0; case.n + 1];
    assert_eq!(
        BodySolver::new(cpu()).solve(&case.form(), &vectors.problem(), GAME_CFM, &mut answer),
        Err(BodySolveError::Solve(SolveError::SizeMismatch {
            matrix: case.n,
            problem: case.n,
            answer: case.n + 1
        }))
    );
    assert!(answer.iter().all(|&v| v == 7.0));
}

/// About a hundred rows on 6 bodies (36 directions at most) leave A with directions where it is only cfm, so x
/// there is b / cfm, past f32 for b = 1e38 with no bounds to stop it.
#[test]
fn an_answer_past_f32_is_refused_and_the_buffer_kept() {
    let case = RandomJForm::new(2, 40, 6);
    let mut vectors = Vectors::free(case.n);
    vectors.b.fill(1e38);
    vectors.lo.fill(f32::NEG_INFINITY);
    vectors.hi.fill(f32::INFINITY);
    let mut answer = vec![7.0; case.n];
    assert_eq!(
        BodySolver::new(cpu()).solve(&case.form(), &vectors.problem(), GAME_CFM, &mut answer),
        Err(BodySolveError::Solve(SolveError::NonFinite))
    );
    assert!(answer.iter().all(|&v| v == 7.0));
}

// The same check as the dense solver's: the caller is the game's legacy SSE code.
#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "a debug build's `run` returns with the halves clear even without the guard: run it with --release"
)]
fn a_solve_returns_with_the_upper_ymm_halves_clear() {
    let case = RandomJForm::new(3, 120, 20);
    let vectors = contacts(55, case.n);
    let mut answer = vec![0.0; case.n];
    let solved =
        BodySolver::new(cpu()).solve(&case.form(), &vectors.problem(), GAME_CFM, &mut answer);
    let in_use = upper_ymm_in_use();
    assert_eq!(solved, Ok(()));
    assert!(
        !in_use,
        "the solve returned with the upper YMM halves in use"
    );
}
