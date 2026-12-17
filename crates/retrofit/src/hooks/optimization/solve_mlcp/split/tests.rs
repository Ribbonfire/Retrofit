use retrofit_mlcp::{Avx2Fma, GAME_CFM, JMatrix, JROW, JScratch};

use super::super::test_contacts::{Contacts, bits};
use super::*;

/// Two builds that never touch, their contacts interleaved as one island list holds them.
fn two_builds() -> Contacts {
    Contacts::new(&[(0, 1), (2, 3), (1, 0), (3, 2)], 4)
}

/// Two builds, the second with all-zero rows: without the CFM its A is zero. A positive b on its normal row starts
/// that row at its upper bound (b / A_ii is infinite), so stage 2 frees its friction rows within half of f32::MAX,
/// and their zero pivot fails the solve.
fn a_failing_second_part() -> Contacts {
    let mut contacts = Contacts::new(&[(0, 1), (2, 3)], 4);
    let second = 2 * 3 * JROW;
    contacts.j[second..].fill(0.0);
    contacts.jinvm[second..].fill(0.0);
    contacts.b[3] = 0.4;
    contacts
}

struct Bench {
    solver: Solver,
    parts: Parts,
    counters: SplitCounters,
}

impl Bench {
    fn new() -> Self {
        let cpu = Avx2Fma::detect().expect("the test machine has AVX2 and FMA");
        Self {
            solver: Solver::new(cpu),
            parts: Parts::default(),
            counters: SplitCounters::new(),
        }
    }

    fn whole(&mut self, contacts: &Contacts, cfm: f32) -> Result<Vec<f32>, SolveError> {
        let mut scratch = JScratch::default();
        let mut matrix = scratch.matrix(contacts.form(), cfm);
        let mut x = vec![0.0; contacts.n];
        self.solver
            .solve(&mut matrix, &contacts.problem(), &mut x)
            .map(|()| x)
    }

    /// The lever in `mode` on this bench's counters, with its solver and parts.
    fn lever(&mut self, mode: LeverMode) -> (SplitLever<'_>, &mut Solver, &mut Parts) {
        let lever = SplitLever {
            mode,
            counters: &self.counters,
        };
        (lever, &mut self.solver, &mut self.parts)
    }

    fn answer(&mut self, contacts: &Contacts, cfm: f32, x: &mut [f32]) -> bool {
        let (lever, solver, parts) = self.lever(LeverMode::On);
        contacts.with_call(cfm, |call| lever.answer(solver, parts, call, x))
    }

    fn check(&mut self, contacts: &Contacts, cfm: f32, whole: Option<&[f32]>) {
        let (lever, solver, parts) = self.lever(LeverMode::Check);
        contacts.with_call(cfm, |call| lever.check(solver, parts, call, whole));
    }

    /// The lever's solve of `contacts` with `matrix` as the A of the whole solve, into a NaN-filled x.
    fn solve(
        &mut self,
        mode: LeverMode,
        contacts: &Contacts,
        matrix: &mut impl Elements,
    ) -> (Result<(), SolveError>, Vec<f32>) {
        let mut x = vec![f32::NAN; contacts.n];
        let (lever, solver, parts) = self.lever(mode);
        let solved = contacts.with_call(GAME_CFM, |call| {
            lever.solve(solver, parts, call, matrix, &mut x)
        });
        (solved, x)
    }
}

#[test]
fn a_call_of_two_builds_is_answered_part_by_part_as_the_whole_answers_it() {
    let mut bench = Bench::new();
    let contacts = two_builds();
    let whole = bench.whole(&contacts, GAME_CFM).expect("the whole solves");
    let mut x = vec![f32::NAN; contacts.n];
    assert!(bench.answer(&contacts, GAME_CFM, &mut x));
    assert_eq!(bits(&x), bits(&whole));
    assert_eq!(
        (bench.counters.solved.get(), bench.counters.parts.get()),
        (1, 2)
    );
}

#[test]
fn a_call_that_is_one_part_or_crosses_parts_is_left_whole_and_x_stays() {
    let mut bench = Bench::new();
    let mut x = vec![7.0; 6];
    assert!(!bench.answer(&Contacts::new(&[(0, 1), (1, 2)], 3), GAME_CFM, &mut x));
    let mut crossing = Contacts::new(&[(0, 1), (2, 3)], 4);
    // The second contact's first friction row, bound to the first contact's normal row.
    crossing.dep[4] = 0;
    assert!(!bench.answer(&crossing, GAME_CFM, &mut x));
    assert_eq!(x, [7.0; 6]);
    let counters = &bench.counters;
    assert_eq!(
        (
            counters.one_part.get(),
            counters.crossing.get(),
            counters.solved.get()
        ),
        (1, 1, 0)
    );
}

#[test]
fn a_part_that_fails_leaves_the_call_whole_and_x_untouched() {
    let mut bench = Bench::new();
    let mut x = vec![7.0; 6];
    assert!(!bench.answer(&a_failing_second_part(), 0.0, &mut x));
    assert_eq!(x, [7.0; 6]);
    assert_eq!(bench.counters.failed.get(), 1);
}

#[test]
fn check_mode_counts_an_equal_answer_and_measures_one_that_differs() {
    let mut bench = Bench::new();
    let contacts = two_builds();
    let whole = bench.whole(&contacts, GAME_CFM).expect("the whole solves");
    bench.check(&contacts, GAME_CFM, Some(&whole));
    let mut nudged = whole.clone();
    let largest = whole
        .iter()
        .fold(0.0f32, |largest, value| largest.max(value.abs()));
    nudged[0] += largest * 1e-5;
    bench.check(&contacts, GAME_CFM, Some(&nudged));
    let counters = &bench.counters;
    assert_eq!(
        (
            counters.equal.get(),
            counters.differ.get(),
            counters.over_bound.get()
        ),
        (1, 1, 1)
    );
    assert_eq!(counters.solved.get(), 2);
}

#[test]
fn check_mode_counts_the_parts_against_a_whole_that_failed_and_the_other_way_round() {
    let mut bench = Bench::new();
    bench.check(&two_builds(), GAME_CFM, None);
    bench.check(&a_failing_second_part(), 0.0, Some(&[0.0; 6]));
    bench.check(&Contacts::new(&[(0, 1), (1, 2)], 3), GAME_CFM, None);
    let counters = &bench.counters;
    assert_eq!(
        (
            counters.gained.get(),
            counters.lost.get(),
            counters.one_part.get()
        ),
        (1, 1, 1)
    );
}

#[test]
fn check_mode_counts_answers_apart_only_in_a_zero_s_sign_as_differing_by_nothing() {
    assert!(!bit_equal(&[0.0], &[-0.0]));
    assert!(bit_equal(&[1.5, -2.0], &[1.5, -2.0]));
    let mut bench = Bench::new();
    let contacts = two_builds();
    let mut whole = bench.whole(&contacts, GAME_CFM).expect("the whole solves");
    let zero = whole
        .iter()
        .position(|&value| value == 0.0)
        .expect("a row at rest");
    whole[zero] = -whole[zero];
    bench.check(&contacts, GAME_CFM, Some(&whole));
    let counters = &bench.counters;
    assert_eq!(
        (
            counters.equal.get(),
            counters.differ.get(),
            counters.over_bound.get()
        ),
        (0, 1, 0)
    );
}

// A matrix of a different size from the call's: a whole solve on it fails before writing x.
fn a_matrix_of_another_size<'f, 's>(
    scratch: &'s mut JScratch,
    other: &'f Contacts,
) -> JMatrix<'f, 's> {
    scratch.matrix(other.form(), GAME_CFM)
}

#[test]
fn on_mode_answers_a_call_that_splits_without_solving_it_whole() {
    let mut bench = Bench::new();
    let contacts = two_builds();
    let whole = bench.whole(&contacts, GAME_CFM).expect("the whole solves");
    let other = Contacts::new(&[(0, 1)], 2);
    let mut scratch = JScratch::default();
    let mut matrix = a_matrix_of_another_size(&mut scratch, &other);
    let (solved, x) = bench.solve(LeverMode::On, &contacts, &mut matrix);
    assert_eq!(solved, Ok(()));
    assert_eq!(bits(&x), bits(&whole));
    assert_eq!(bench.counters.solved.get(), 1);
}

#[test]
fn on_mode_solves_a_call_that_does_not_split_whole() {
    let mut bench = Bench::new();
    let contacts = Contacts::new(&[(0, 1), (1, 2)], 3);
    let whole = bench.whole(&contacts, GAME_CFM).expect("the whole solves");
    let mut scratch = JScratch::default();
    let mut matrix = scratch.matrix(contacts.form(), GAME_CFM);
    let (solved, x) = bench.solve(LeverMode::On, &contacts, &mut matrix);
    assert_eq!(solved, Ok(()));
    assert_eq!(bits(&x), bits(&whole));
    assert_eq!(
        (bench.counters.one_part.get(), bench.counters.solved.get()),
        (1, 0)
    );
}

#[test]
fn check_mode_answers_with_the_whole_and_compares_its_parts_with_it() {
    let mut bench = Bench::new();
    let contacts = two_builds();
    let whole = bench.whole(&contacts, GAME_CFM).expect("the whole solves");
    let mut scratch = JScratch::default();
    let mut matrix = scratch.matrix(contacts.form(), GAME_CFM);
    let (solved, x) = bench.solve(LeverMode::Check, &contacts, &mut matrix);
    assert_eq!(solved, Ok(()));
    assert_eq!(bits(&x), bits(&whole));
    let counters = &bench.counters;
    assert_eq!(
        (
            counters.solved.get(),
            counters.equal.get(),
            counters.gained.get()
        ),
        (1, 1, 0)
    );
    let (failed, _) = bench.solve(
        LeverMode::Check,
        &contacts,
        &mut a_matrix_of_another_size(&mut scratch, &Contacts::new(&[(0, 1)], 2)),
    );
    assert!(
        matches!(failed, Err(SolveError::SizeMismatch { .. })),
        "{failed:?}"
    );
    assert_eq!(bench.counters.gained.get(), 1);
}

#[test]
fn off_mode_solves_whole_and_leaves_the_parts_alone() {
    let mut bench = Bench::new();
    let contacts = two_builds();
    let whole = bench.whole(&contacts, GAME_CFM).expect("the whole solves");
    let mut scratch = JScratch::default();
    let mut matrix = scratch.matrix(contacts.form(), GAME_CFM);
    let (solved, x) = bench.solve(LeverMode::Off, &contacts, &mut matrix);
    assert_eq!(solved, Ok(()));
    assert_eq!(bits(&x), bits(&whole));
    let counters = &bench.counters;
    assert_eq!(
        (
            counters.solved.get(),
            counters.one_part.get(),
            counters.failed.get()
        ),
        (0, 0, 0)
    );
}
