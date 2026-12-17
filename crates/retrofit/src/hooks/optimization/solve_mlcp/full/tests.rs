use std::cell::Cell;

use retrofit_mlcp::{BodyFormError, BodySolveError, GAME_CFM};

use super::super::solve_in_place;
use super::super::test_contacts::bits;
use super::*;
use crate::config::LeverMode;
use crate::game::bullet::DantzigSolver;
use crate::game::bullet::mlcp_solver::test_objects::{BLOCKS, CONTACT_ROWS, N, TestSolver};
use crate::game::bullet::test_objects::DEFAULT_LIMIT;
use crate::stats::{BodyCounters, SolverCounters, SplitCounters};

fn cpu() -> Avx2Fma {
    Avx2Fma::detect().expect("the test machine has AVX2 and FMA")
}

fn call_of(solver: &mut TestSolver) -> Call {
    let dantzig = solver.dantzig();
    let (a, b, x, lo, hi, dependency) = solver.call();
    Call {
        solver: dantzig,
        a,
        b,
        x,
        lo,
        hi,
        dependency,
    }
}

fn pending(cfm: f32) -> Pending {
    Pending {
        cfm,
        contact_rows: CONTACT_ROWS,
    }
}

fn solve(solver: &mut TestSolver, pending: Pending) -> UnformedEnd {
    solve_with(solver, pending, LeverMode::On, &SplitCounters::new())
}

/// The split in `mode` with the body path off.
fn solve_with(
    solver: &mut TestSolver,
    pending: Pending,
    mode: LeverMode,
    counters: &SplitCounters,
) -> UnformedEnd {
    let body = BodyCounters::new();
    let levers = Levers {
        body: body_off(&body),
        split: SplitLever { mode, counters },
    };
    solve_levers(solver, pending, levers)
}

/// The body path in `mode`, with no size threshold, before the split on.
fn solve_body(
    solver: &mut TestSolver,
    pending: Pending,
    mode: LeverMode,
    counters: &BodyCounters,
) -> UnformedEnd {
    let split = SplitCounters::new();
    let levers = Levers {
        body: BodyLever {
            mode,
            counters,
            min_rows: 0,
        },
        split: SplitLever {
            mode: LeverMode::On,
            counters: &split,
        },
    };
    solve_levers(solver, pending, levers)
}

fn solve_levers(solver: &mut TestSolver, pending: Pending, levers: Levers<'_>) -> UnformedEnd {
    let mut call = call_of(solver);
    // SAFETY: the test object's own members, past its formation, used by this thread only.
    unsafe { solve_unformed(cpu(), &mut call, pending, levers) }
}

fn body_off(counters: &BodyCounters) -> BodyLever<'_> {
    BodyLever {
        mode: LeverMode::Off,
        counters,
        min_rows: 0,
    }
}

// Leaves A as a skipped formation does: the diagonal blocks as the game forms them, NaN everywhere else.
fn unform(solver: &mut TestSolver) {
    let block_of: Vec<usize> = BLOCKS
        .iter()
        .enumerate()
        .flat_map(|(block, &(rows, _, _))| (0..rows).map(move |_| block))
        .collect();
    let a = solver.a_mut();
    for i in 0..N {
        for j in 0..N {
            if block_of[i] != block_of[j] {
                a[i * N + j] = f32::NAN;
            }
        }
    }
}

#[test]
fn an_unformed_a_is_answered_from_its_j_form_whatever_lies_off_its_diagonal_blocks() {
    let mut formed = TestSolver::new(GAME_CFM);
    // SAFETY: as in `solve`.
    unsafe { solve_in_place(cpu(), &mut call_of(&mut formed)) }.expect("the dense solve answers");

    let mut intact = TestSolver::new(GAME_CFM);
    assert_eq!(solve(&mut intact, pending(GAME_CFM)), UnformedEnd::Answered);
    let mut unformed = TestSolver::new(GAME_CFM);
    unform(&mut unformed);
    assert_eq!(
        solve(&mut unformed, pending(GAME_CFM)),
        UnformedEnd::Answered
    );

    assert_eq!(
        bits(unformed.x()),
        bits(intact.x()),
        "the J-form path never reads off the diagonal blocks"
    );
    for (j, dense) in unformed.x().iter().zip(formed.x()) {
        assert!(
            (j - dense).abs() <= 1e-5,
            "{:?} against {:?}",
            unformed.x(),
            formed.x()
        );
    }
}

#[test]
fn the_body_path_answers_an_unformed_call_as_the_dense_path_does_and_counts_it() {
    let mut dense = TestSolver::new(GAME_CFM);
    unform(&mut dense);
    assert_eq!(solve(&mut dense, pending(GAME_CFM)), UnformedEnd::Answered);
    assert!(
        dense.x().iter().any(|&value| value != 0.0),
        "{:?}",
        dense.x()
    );
    let counters = BodyCounters::new();
    let mut body = TestSolver::new(GAME_CFM);
    unform(&mut body);
    assert_eq!(
        solve_body(&mut body, pending(GAME_CFM), LeverMode::On, &counters),
        UnformedEnd::Answered
    );
    for (b, d) in body.x().iter().zip(dense.x()) {
        assert!(
            (b - d).abs() <= 1e-5,
            "{:?} against {:?}",
            body.x(),
            dense.x()
        );
    }
    assert_eq!(counters.solved.get(), 1);
}

#[test]
fn a_call_the_body_path_hands_on_ends_as_the_dense_path_alone_ends_it() {
    for cfm in [0.0, -100.0] {
        let mut alone = TestSolver::new(cfm);
        unform(&mut alone);
        let alone_end = solve(&mut alone, pending(cfm));
        let counters = BodyCounters::new();
        let mut handed_on = TestSolver::new(cfm);
        unform(&mut handed_on);
        let end = solve_body(&mut handed_on, pending(cfm), LeverMode::On, &counters);
        assert_eq!(end, alone_end, "cfm {cfm}");
        assert_eq!(bits(handed_on.x()), bits(alone.x()), "cfm {cfm}");
        assert_eq!(bits(handed_on.a()), bits(alone.a()), "cfm {cfm}");
        let expected = BodyCounters::new();
        expected.handed_on(BodySolveError::Form(BodyFormError::CfmNotPositive));
        assert_eq!(counters.snapshot(), expected.snapshot(), "cfm {cfm}");
    }
}

#[test]
fn body_check_mode_leaves_the_dense_path_s_answer_and_counts_the_body_path_beside_it() {
    let mut dense = TestSolver::new(GAME_CFM);
    unform(&mut dense);
    assert_eq!(solve(&mut dense, pending(GAME_CFM)), UnformedEnd::Answered);
    let counters = BodyCounters::new();
    let mut checked = TestSolver::new(GAME_CFM);
    unform(&mut checked);
    assert_eq!(
        solve_body(&mut checked, pending(GAME_CFM), LeverMode::Check, &counters),
        UnformedEnd::Answered
    );
    assert_eq!(bits(checked.x()), bits(dense.x()));
    assert_eq!(counters.solved.get(), 1);
    assert_eq!(counters.equal.get() + counters.differ.get(), 1);
    assert_eq!(counters.outside.get(), 0);
}

#[test]
fn body_off_mode_counts_nothing() {
    let counters = BodyCounters::new();
    let mut solver = TestSolver::new(GAME_CFM);
    unform(&mut solver);
    assert_eq!(
        solve_body(&mut solver, pending(GAME_CFM), LeverMode::Off, &counters),
        UnformedEnd::Answered
    );
    assert_eq!(counters.snapshot(), BodyCounters::new().snapshot());
}

#[test]
fn every_split_mode_answers_a_one_part_call_as_the_whole_and_only_on_and_check_count_it() {
    let off = SplitCounters::new();
    let mut whole = TestSolver::new(GAME_CFM);
    unform(&mut whole);
    assert_eq!(
        solve_with(&mut whole, pending(GAME_CFM), LeverMode::Off, &off),
        UnformedEnd::Answered
    );
    assert_eq!(off.snapshot(), SplitCounters::new().snapshot());
    for mode in [LeverMode::On, LeverMode::Check] {
        let counters = SplitCounters::new();
        let mut solver = TestSolver::new(GAME_CFM);
        unform(&mut solver);
        assert_eq!(
            solve_with(&mut solver, pending(GAME_CFM), mode, &counters),
            UnformedEnd::Answered
        );
        assert_eq!(bits(solver.x()), bits(whole.x()), "{mode:?}");
        assert_eq!(
            (counters.one_part.get(), counters.solved.get()),
            (1, 0),
            "{mode:?}"
        );
    }
}

#[test]
fn check_mode_leaves_a_failed_whole_solve_to_the_rebuild() {
    let cfm = -100.0;
    let counters = SplitCounters::new();
    let mut solver = TestSolver::new(cfm);
    unform(&mut solver);
    let end = solve_with(&mut solver, pending(cfm), LeverMode::Check, &counters);
    assert!(
        matches!(
            end,
            UnformedEnd::Rebuilt(RebuildReason::Solve(SolveError::NotPositive))
        ),
        "{end:?}"
    );
    assert_eq!(solver.x(), [0.0; N]);
    assert_eq!(counters.one_part.get(), 1);
}

#[test]
fn a_j_form_that_disagrees_with_the_call_is_not_used_and_x_stays() {
    let mut diagonal = TestSolver::new(GAME_CFM);
    unform(&mut diagonal);
    let first = diagonal.a()[0];
    diagonal.a_mut()[0] = f32::from_bits(first.to_bits() + 1);
    assert_eq!(
        solve(&mut diagonal, pending(GAME_CFM)),
        UnformedEnd::Unanswered(Unanswered::Check)
    );
    assert_eq!(diagonal.x(), [0.0; N]);

    // Row 1 against row 0, inside the first block: formed by the game whatever else was skipped.
    let mut in_block = TestSolver::new(GAME_CFM);
    unform(&mut in_block);
    let lower = in_block.a()[N];
    in_block.a_mut()[N] = f32::from_bits(lower.to_bits() + 1);
    assert_eq!(
        solve(&mut in_block, pending(GAME_CFM)),
        UnformedEnd::Unanswered(Unanswered::Check)
    );
    assert_eq!(in_block.x(), [0.0; N]);

    let mut cfm = TestSolver::new(GAME_CFM);
    assert_eq!(
        solve(&mut cfm, pending(GAME_CFM * 2.0)),
        UnformedEnd::Unanswered(Unanswered::Check)
    );

    let mut foreign = TestSolver::new(GAME_CFM);
    let mut other = DantzigSolver::with_limit(DEFAULT_LIMIT);
    let mut call = call_of(&mut foreign);
    call.solver = &raw mut other;
    let (body, split) = (BodyCounters::new(), SplitCounters::new());
    let levers = Levers {
        body: body_off(&body),
        split: SplitLever {
            mode: LeverMode::On,
            counters: &split,
        },
    };
    // SAFETY: as in `solve`; the other solver object is live too.
    let end = unsafe { solve_unformed(cpu(), &mut call, pending(GAME_CFM), levers) };
    assert_eq!(end, UnformedEnd::Unanswered(Unanswered::Check));

    let mut rows = TestSolver::new(GAME_CFM);
    let three_rows = Pending {
        cfm: GAME_CFM,
        contact_rows: 3,
    };
    assert_eq!(
        solve(&mut rows, three_rows),
        UnformedEnd::Unanswered(Unanswered::Relocate)
    );
}

#[test]
fn a_j_form_solve_that_fails_rebuilds_a_as_the_game_forms_it() {
    // A negative CFM larger than every term leaves A negative definite: no factor exists.
    let cfm = -100.0;
    let mut solver = TestSolver::new(cfm);
    unform(&mut solver);
    let end = solve(&mut solver, pending(cfm));
    assert!(
        matches!(
            end,
            UnformedEnd::Rebuilt(RebuildReason::Solve(SolveError::NotPositive))
        ),
        "{end:?}"
    );
    assert_eq!(bits(solver.a()), bits(TestSolver::new(cfm).a()));
    assert_eq!(solver.x(), [0.0; N]);

    let mut dependency = TestSolver::new(GAME_CFM);
    unform(&mut dependency);
    dependency.dependencies_mut()[1] = 99;
    assert_eq!(
        solve(&mut dependency, pending(GAME_CFM)),
        UnformedEnd::Rebuilt(RebuildReason::BadDependency)
    );
    assert_eq!(bits(dependency.a()), bits(TestSolver::new(GAME_CFM).a()));
}

#[test]
fn a_bad_dependency_on_a_disagreeing_j_form_leaves_a_unrebuilt() {
    let mut solver = TestSolver::new(GAME_CFM);
    unform(&mut solver);
    solver.dependencies_mut()[1] = 99;
    let first = solver.a()[0];
    solver.a_mut()[0] = f32::from_bits(first.to_bits() + 1);
    let a = bits(solver.a());
    assert_eq!(
        solve(&mut solver, pending(GAME_CFM)),
        UnformedEnd::Unanswered(Unanswered::Check)
    );
    assert_eq!(bits(solver.a()), a, "A stays as the call passed it");
}

#[test]
fn a_start_past_the_limit_and_an_unreadable_call_leave_everything_as_it_was() {
    let mut over = TestSolver::new(GAME_CFM);
    unform(&mut over);
    over.x_mut()[2] = DEFAULT_LIMIT;
    let a = bits(over.a());
    assert_eq!(solve(&mut over, pending(GAME_CFM)), UnformedEnd::OverLimit);
    assert_eq!(over.x(), [0.0, 0.0, DEFAULT_LIMIT, 0.0, 0.0]);
    assert_eq!(bits(over.a()), a);

    let mut layout = TestSolver::new(GAME_CFM);
    layout.object_mut().set_lo_size(3);
    assert_eq!(
        solve(&mut layout, pending(GAME_CFM)),
        UnformedEnd::Unanswered(Unanswered::Layout)
    );
}

// A full dispatch over the test's own counters, table and switches.
struct Fixture {
    solver: SolverCounters,
    full: FullCounters,
    table: Table<2>,
    off: AtomicBool,
    paused: AtomicBool,
    skipping_off: AtomicBool,
}

impl Fixture {
    fn new() -> Self {
        Self {
            solver: SolverCounters::new(),
            full: FullCounters::new(),
            table: Table::new(),
            off: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            skipping_off: AtomicBool::new(false),
        }
    }

    fn dispatch(&self) -> FullDispatch<'_, 2> {
        FullDispatch {
            dispatch: Dispatch {
                counters: &self.solver,
                off: &self.off,
                paused: &self.paused,
            },
            counters: &self.full,
            table: &self.table,
            skipping_off: &self.skipping_off,
        }
    }

    // Runs an unformed call that ends as `end`, the game answering `game` if asked; returns the call's answer and
    // whether the game was asked.
    fn unformed(&self, end: UnformedEnd, game: bool) -> (bool, bool) {
        let asked = Cell::new(false);
        let answer = self.dispatch().unformed(
            || end,
            || {
                asked.set(true);
                game
            },
        );
        (answer, asked.get())
    }

    fn skipping_off(&self) -> bool {
        self.skipping_off.load(Ordering::Relaxed)
    }
}

#[test]
fn a_call_takes_its_record_once() {
    let fixture = Fixture::new();
    let a = 0x1000 as *const MatrixX;
    fixture
        .table
        .record(a as usize, pending(GAME_CFM))
        .expect("room");
    assert_eq!(fixture.dispatch().take(a), Some(pending(GAME_CFM)));
    assert_eq!(fixture.dispatch().take(a), None);
}

#[test]
fn answered_rebuilt_and_over_limit_calls_end_as_the_game_would_and_keep_skipping_on() {
    let answered = Fixture::new();
    assert_eq!(
        answered.unformed(UnformedEnd::Answered, false),
        (true, false)
    );
    answered.full.assert_counted(|c| c.j_answered.bump());

    let failed = Fixture::new();
    let not_positive = UnformedEnd::Rebuilt(RebuildReason::Solve(SolveError::NotPositive));
    assert_eq!(failed.unformed(not_positive, true), (true, true));
    failed.full.assert_counted(|c| {
        c.j_failed.of(SolveError::NotPositive).bump();
        c.rebuilt_true.bump();
    });

    let dependency = Fixture::new();
    let bad = UnformedEnd::Rebuilt(RebuildReason::BadDependency);
    assert_eq!(dependency.unformed(bad, false), (false, true));
    dependency.full.assert_counted(|c| {
        c.j_bad_dependency.bump();
        c.rebuilt_false.bump();
    });

    let over = Fixture::new();
    assert_eq!(over.unformed(UnformedEnd::OverLimit, true), (false, false));
    over.full.assert_counted(|c| c.over_limit.bump());

    for fixture in [answered, failed, dependency, over] {
        assert!(!fixture.skipping_off());
    }
}

#[test]
fn an_unanswered_call_is_false_without_the_game_and_stops_skipping() {
    type Bump = fn(&FullCounters);
    let reasons: [(Unanswered, Bump); 5] = [
        (Unanswered::Layout, |c| c.layout.bump()),
        (Unanswered::Relocate, |c| c.relocate_failed.bump()),
        (Unanswered::Check, |c| c.check_failed.bump()),
        (Unanswered::Rebuild, |c| c.rebuild_failed.bump()),
        (Unanswered::Unavailable, |c| c.unavailable.bump()),
    ];
    for (reason, bump) in reasons {
        let fixture = Fixture::new();
        assert_eq!(
            fixture.unformed(UnformedEnd::Unanswered(reason), true),
            (false, false)
        );
        fixture.full.assert_counted(bump);
        assert!(fixture.skipping_off(), "{reason:?}");
        assert!(
            !fixture.off.load(Ordering::Relaxed),
            "ours stays on: {reason:?}"
        );
    }
}

#[test]
fn a_panic_on_either_path_turns_ours_and_skipping_off() {
    let unformed = Fixture::new();
    let answer = unformed.dispatch().unformed(
        || panic!("a panic in the J-form path"),
        || unreachable!("never asked"),
    );
    assert!(!answer);
    assert!(unformed.off.load(Ordering::Relaxed) && unformed.skipping_off());
    let after = unformed.dispatch().unformed(
        || unreachable!("ours is off"),
        || unreachable!("never asked"),
    );
    assert!(!after);
    unformed.full.assert_counted(|c| {
        c.panicked.bump();
        c.off.bump();
    });

    let formed = Fixture::new();
    let answer = formed.dispatch().formed(
        || panic!("a panic on the safe path"),
        || {
            assert!(
                formed.skipping_off(),
                "skipping stops before the game's solver runs"
            );
            true
        },
    );
    assert!(answer, "the game's solver answers a formed A");
    assert!(formed.off.load(Ordering::Relaxed) && formed.skipping_off());
}

#[test]
fn an_unformed_call_after_ours_went_off_stops_skipping() {
    let fixture = Fixture::new();
    fixture.off.store(true, Ordering::Relaxed);
    let answer = fixture.dispatch().unformed(
        || unreachable!("ours is off"),
        || unreachable!("never asked"),
    );
    assert!(!answer);
    assert!(fixture.skipping_off());
    fixture.full.assert_counted(|c| c.off.bump());
}

// With the player's switch off, new skips stop (`formation`) but the unformed matrices already recorded are still left
// to our solver, since the game could answer none of them; switched on again, both run as before. Nothing is turned
// off for good.
#[test]
fn the_players_switch_passes_formed_calls_to_the_game_and_still_answers_the_unformed_ones() {
    let fixture = Fixture::new();
    fixture.paused.store(true, Ordering::Relaxed);
    assert!(
        fixture
            .dispatch()
            .formed(|| unreachable!("ours is paused"), || true)
    );
    assert_eq!(
        fixture.unformed(UnformedEnd::Answered, false),
        (true, false)
    );
    assert!(!fixture.skipping_off() && !fixture.off.load(Ordering::Relaxed));
    fixture.paused.store(false, Ordering::Relaxed);
    assert!(
        fixture
            .dispatch()
            .formed(|| Ok(()), || unreachable!("ours answers"))
    );
    assert_eq!(fixture.solver.answered.get(), 1);
    assert_eq!(fixture.solver.skipped_while_off.get(), 1);
    fixture.full.assert_counted(|c| c.j_answered.bump());
}

#[test]
fn a_formed_a_takes_the_safe_path() {
    let fixture = Fixture::new();
    assert!(
        fixture
            .dispatch()
            .formed(|| Ok(()), || unreachable!("never asked"))
    );
    assert_eq!(fixture.solver.answered.get(), 1);
    assert!(!fixture.skipping_off());
}
