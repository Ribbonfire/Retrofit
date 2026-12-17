use retrofit_mlcp::{
    Avx2Fma, BodyFormError, BodySolveError, Elements, GAME_CFM, JROW, JScratch, Solver,
};

use super::super::test_contacts::{Contacts, bits};
use super::*;

/// One island of three bodies, each touching the other two, pressed together: a positive b on every normal row, so
/// the answer is not all zeros (with Contacts' own b it is, and every answer would equal every other).
fn island() -> Contacts {
    let mut contacts = Contacts::new(&[(0, 1), (1, 2), (2, 0)], 3);
    for (row, b) in contacts.b.iter_mut().enumerate().step_by(3) {
        *b = 0.3 + 0.1 * row as f32;
    }
    contacts
}

/// One contact between two bodies: three rows, under a threshold of four.
fn one_contact() -> Contacts {
    Contacts::new(&[(0, 1)], 2)
}

const MIN_ROWS: usize = 4;

struct Bench {
    dense: Solver,
    body: BodySolver,
    beside: Vec<f32>,
    counters: BodyCounters,
    min_rows: usize,
}

/// How a lever's solve ended: its result, the x it left (NaN-filled before), and whether it asked the dense path.
struct Outcome {
    solved: Result<(), SolveError>,
    x: Vec<f32>,
    dense_asked: bool,
}

impl Bench {
    fn new() -> Self {
        let cpu = Avx2Fma::detect().expect("the test machine has AVX2 and FMA");
        Self {
            dense: Solver::new(cpu),
            body: BodySolver::new(cpu),
            beside: Vec::new(),
            counters: BodyCounters::new(),
            min_rows: MIN_ROWS,
        }
    }

    /// The lever in `mode` on `call`, with `dense` as the dense path.
    fn run_with(
        &mut self,
        mode: LeverMode,
        call: JProblem<'_>,
        dense: impl FnOnce(&mut Solver, &mut [f32]) -> Result<(), SolveError>,
    ) -> Outcome {
        let mut x = vec![f32::NAN; call.problem.n()];
        let mut dense_asked = false;
        let lever = BodyLever {
            mode,
            counters: &self.counters,
            min_rows: self.min_rows,
        };
        let solver = &mut self.dense;
        let solved = lever.solve(&mut self.body, &mut self.beside, call, &mut x, |x| {
            dense_asked = true;
            dense(solver, x)
        });
        Outcome {
            solved,
            x,
            dense_asked,
        }
    }

    /// The lever in `mode` on `call`, with the whole dense solve of `matrix` as the dense path.
    fn run(&mut self, mode: LeverMode, call: JProblem<'_>, matrix: &mut impl Elements) -> Outcome {
        self.run_with(mode, call, |solver, x| {
            solver.solve(matrix, call.problem, x)
        })
    }

    /// The lever in `mode` on `contacts` at `cfm`.
    fn run_contacts(&mut self, mode: LeverMode, contacts: &Contacts, cfm: f32) -> Outcome {
        let mut scratch = JScratch::default();
        let mut matrix = scratch.matrix(contacts.form(), cfm);
        contacts.with_call(cfm, |call| self.run(mode, call, &mut matrix))
    }
}

fn counted(reason: BodySolveError) -> BodyCounters {
    let counters = BodyCounters::new();
    counters.handed_on(reason);
    counters
}

/// `ours` against `reference` on `contacts`, by the `Agreement` criterion with the bounds of the bench's last body
/// solve.
fn agreement(bench: &Bench, contacts: &Contacts, ours: &[f32], reference: &[f32]) -> Agreement {
    let (lo, hi) = bench.body.stage2_bounds();
    Agreement::measure(&contacts.b, ours, reference, lo, hi)
}

#[test]
fn on_mode_answers_in_body_space_without_asking_the_dense_path() {
    let mut bench = Bench::new();
    let contacts = island();
    let dense = bench.run_contacts(LeverMode::Off, &contacts, GAME_CFM);
    assert_eq!(dense.solved, Ok(()));
    assert!(
        dense.x.iter().any(|&value| value != 0.0),
        "the island is pressed: {:?}",
        dense.x
    );
    let body = bench.run_contacts(LeverMode::On, &contacts, GAME_CFM);
    assert_eq!(body.solved, Ok(()));
    assert!(!body.dense_asked);
    let measured = agreement(&bench, &contacts, &body.x, &dense.x);
    assert!(
        measured.matches() && measured.rel <= 1e-5,
        "{measured:?}: {:?} against {:?}",
        body.x,
        dense.x
    );
    assert_eq!(bench.counters.solved.get(), 1);
}

// Body 0's JinvM rows with their sign flipped: a negative mass, so A is not J M^-1 J^T there.
fn negative_mass(contacts: &mut Contacts, body: i32) {
    for block in contacts.blocks.clone() {
        for (side, on) in [block.body_a, block.body_b].into_iter().enumerate() {
            if on == body {
                let start = (2 * block.row as usize + side * block.rows as usize) * JROW;
                for value in &mut contacts.jinvm[start..start + block.rows as usize * JROW] {
                    *value = -*value;
                }
            }
        }
    }
}

#[test]
fn each_call_the_body_path_hands_on_ends_as_the_dense_path_alone_ends_it_and_is_counted() {
    let mut not_finite = island();
    not_finite.j[0] = f32::NAN;
    not_finite.jinvm[0] = f32::NAN;
    let mut negative = island();
    negative_mass(&mut negative, 0);
    let mut nan_b = island();
    nan_b.b[0] = f32::NAN;
    let cases = [
        (
            "a CFM of 0",
            island(),
            0.0,
            BodySolveError::Form(BodyFormError::CfmNotPositive),
        ),
        (
            "a negative CFM",
            island(),
            -100.0,
            BodySolveError::Form(BodyFormError::CfmNotPositive),
        ),
        (
            "a NaN row",
            not_finite,
            GAME_CFM,
            BodySolveError::Form(BodyFormError::NonFinite { body: 0 }),
        ),
        (
            "a negative mass",
            negative,
            GAME_CFM,
            BodySolveError::Form(BodyFormError::NotSemiDefinite { body: 0 }),
        ),
        (
            "a NaN in b",
            nan_b,
            GAME_CFM,
            BodySolveError::Solve(SolveError::NonFinite),
        ),
    ];
    for (what, contacts, cfm, reason) in cases {
        let mut bench = Bench::new();
        let alone = bench.run_contacts(LeverMode::Off, &contacts, cfm);
        let handed_on = bench.run_contacts(LeverMode::On, &contacts, cfm);
        assert!(handed_on.dense_asked, "{what}");
        assert_eq!(handed_on.solved, alone.solved, "{what}");
        assert_eq!(bits(&handed_on.x), bits(&alone.x), "{what}");
        assert_eq!(
            bench.counters.snapshot(),
            counted(reason).snapshot(),
            "{what}"
        );
    }
}

#[test]
fn a_problem_of_another_size_than_its_j_form_goes_to_the_dense_path_and_is_counted() {
    // The threshold reads the problem's size, above which the J-form's three rows are refused.
    let (contacts, other) = (one_contact(), island());
    let (form, problem) = (contacts.form(), other.problem());
    let call = JProblem {
        form: &form,
        cfm: GAME_CFM,
        problem: &problem,
    };
    let mut scratch = JScratch::default();
    let mut matrix = scratch.matrix(contacts.form(), GAME_CFM);
    let mut bench = Bench::new();
    let alone = bench.run(LeverMode::Off, call, &mut matrix);
    let handed_on = bench.run(LeverMode::On, call, &mut matrix);
    assert!(
        matches!(alone.solved, Err(SolveError::SizeMismatch { .. })),
        "{:?}",
        alone.solved
    );
    assert_eq!(handed_on.solved, alone.solved);
    assert_eq!(bits(&handed_on.x), bits(&alone.x));
    let reason = BodySolveError::Form(BodyFormError::SizeMismatch {
        form: 3,
        problem: 9,
    });
    assert_eq!(bench.counters.snapshot(), counted(reason).snapshot());
}

#[test]
fn a_call_under_the_threshold_goes_to_the_dense_path_in_either_mode() {
    for mode in [LeverMode::On, LeverMode::Check] {
        let mut bench = Bench::new();
        let outcome = bench.run_contacts(mode, &one_contact(), GAME_CFM);
        assert_eq!(outcome.solved, Ok(()), "{mode:?}");
        assert!(outcome.dense_asked, "{mode:?}");
        let expected = BodyCounters::new();
        expected.small.bump();
        assert_eq!(bench.counters.snapshot(), expected.snapshot(), "{mode:?}");
        assert!(bench.beside.is_empty(), "{mode:?}: the body path never ran");
    }
}

#[test]
fn check_mode_answers_with_the_dense_path_and_counts_the_body_path_beside_it() {
    let mut bench = Bench::new();
    let contacts = island();
    let dense = bench.run_contacts(LeverMode::Off, &contacts, GAME_CFM);
    let checked = bench.run_contacts(LeverMode::Check, &contacts, GAME_CFM);
    assert_eq!(checked.solved, Ok(()));
    assert!(checked.dense_asked);
    assert_eq!(bits(&checked.x), bits(&dense.x), "x is the dense path's");
    let counters = &bench.counters;
    assert_eq!(counters.solved.get(), 1);
    assert_eq!(counters.equal.get() + counters.differ.get(), 1);
    assert_eq!(
        (
            counters.outside.get(),
            counters.lost.get(),
            counters.gained.get()
        ),
        (0, 0, 0)
    );
    assert!(agreement(&bench, &contacts, &bench.beside, &dense.x).rel <= 1e-5);
}

#[test]
fn check_mode_counts_a_body_answer_where_the_dense_path_failed_and_leaves_x_as_the_dense_path_did()
{
    let mut bench = Bench::new();
    let contacts = island();
    let failed = contacts.with_call(GAME_CFM, |call| {
        bench.run_with(LeverMode::Check, call, |_, _| {
            Err(SolveError::NoConvergence)
        })
    });
    assert_eq!(failed.solved, Err(SolveError::NoConvergence));
    assert!(
        failed.x.iter().all(|value| value.is_nan()),
        "{:?}",
        failed.x
    );
    assert_eq!(
        (bench.counters.gained.get(), bench.counters.solved.get()),
        (1, 1)
    );

    let mut bench = Bench::new();
    let solved = contacts.with_call(0.0, |call| {
        bench.run_with(LeverMode::Check, call, |_, x| {
            x.fill(0.25);
            Ok(())
        })
    });
    assert_eq!(solved.solved, Ok(()));
    assert_eq!(solved.x, vec![0.25; contacts.n]);
    assert_eq!(bench.counters.lost.get(), 1);
}

#[test]
fn check_mode_measures_how_far_an_answer_that_differs_lies() {
    let mut bench = Bench::new();
    let contacts = island();
    let body = bench.run_contacts(LeverMode::On, &contacts, GAME_CFM).x;
    let largest = body
        .iter()
        .fold(0.0f32, |largest, value| largest.max(value.abs()));
    let (mut near, mut far) = (body.clone(), body.clone());
    near[0] += largest * 1e-5;
    far[0] += largest * 0.1;
    let lever = BodyLever {
        mode: LeverMode::Check,
        counters: &bench.counters,
        min_rows: MIN_ROWS,
    };
    for dense in [&body, &near, &far] {
        contacts.with_call(GAME_CFM, |call| {
            lever.check(&mut bench.body, &mut bench.beside, call, Some(dense));
        });
    }
    let counters = &bench.counters;
    assert_eq!(
        (
            counters.equal.get(),
            counters.differ.get(),
            counters.outside.get()
        ),
        (1, 2, 1)
    );
}

#[test]
fn off_mode_leaves_the_body_path_alone_and_counts_no_call_under_the_threshold() {
    for contacts in [island(), one_contact()] {
        let mut bench = Bench::new();
        let outcome = bench.run_contacts(LeverMode::Off, &contacts, GAME_CFM);
        assert_eq!(outcome.solved, Ok(()));
        assert!(outcome.dense_asked);
        assert_eq!(bench.counters.snapshot(), BodyCounters::new().snapshot());
        assert!(bench.beside.is_empty());
    }
}

#[test]
fn a_call_of_exactly_the_threshold_s_rows_is_tried_and_one_row_short_of_it_is_not() {
    let contacts = island();
    for (min_rows, solved_and_small) in [(contacts.n, (1, 0)), (contacts.n + 1, (0, 1))] {
        let mut bench = Bench::new();
        bench.min_rows = min_rows;
        let outcome = bench.run_contacts(LeverMode::On, &contacts, GAME_CFM);
        assert_eq!(outcome.solved, Ok(()));
        let counters = &bench.counters;
        assert_eq!(
            (counters.solved.get(), counters.small.get()),
            solved_and_small,
            "min_rows {min_rows}"
        );
    }
}

const UNBOUNDED: f64 = f32::MAX as f64;

/// `measured` on two rows with no upper bound, against the relative difference and verdict expected.
fn assert_measured(
    what: &str,
    b: [f32; 2],
    answers: [[f32; 2]; 2],
    lo: [f64; 2],
    expected: (f64, bool),
) {
    let [dense, body] = answers;
    let (relative, inside) = measured(&b, &dense, &body, &lo, &[UNBOUNDED; 2]);
    assert_eq!(inside, expected.1, "{what}");
    assert!(
        relative == expected.0 || (relative - expected.0).abs() <= 1e-6 * expected.0.max(1.0),
        "{what}: {relative} against {}",
        expected.0
    );
}

#[test]
fn the_comparison_takes_the_larger_difference_and_the_bound_states_and_refuses_what_is_not_finite()
{
    let free = [-UNBOUNDED; 2];
    let finite = [1.0; 2];
    assert_measured(
        "close, both free",
        finite,
        [[1.0, 2.0], [1.0, 2.001]],
        free,
        (0.0005, true),
    );
    let refused = (f64::INFINITY, false);
    assert_measured(
        "a NaN in the body answer",
        finite,
        [[1.0, 2.0], [1.0, f32::NAN]],
        free,
        refused,
    );
    assert_measured(
        "an infinity in the dense answer",
        finite,
        [[f32::INFINITY, 2.0], [1.0, 2.0]],
        free,
        refused,
    );
    assert_measured(
        "apart only on the finite rows, whose scale is small",
        [1.0, f32::INFINITY],
        [[0.01, 100.0], [0.02, 100.0]],
        free,
        (1.0, false),
    );
    assert_measured(
        "close, but one row of two leaves its lower bound",
        finite,
        [[1.0, 0.0], [1.0, 0.001]],
        [0.0; 2],
        (0.001, false),
    );
}
