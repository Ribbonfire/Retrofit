use std::cell::Cell;
use std::sync::atomic::AtomicU32;

use retrofit_mlcp::GAME_CFM;

use super::*;
use crate::game::bullet::mlcp_solver::test_objects::{CONTACT_ROWS, TestSolver};
use crate::game::bullet::test_objects::{
    self, CallPointers, DEFAULT_LIMIT, TestArray, TestCall, TestVector,
};
use crate::hooks::optimization::unformed::Pending;

fn cpu() -> Avx2Fma {
    Avx2Fma::detect().expect("the test machine has AVX2 and FMA")
}

fn call_of(test: &mut TestCall) -> Call {
    let CallPointers {
        solver,
        a,
        b,
        x,
        lo,
        hi,
        dependency,
    } = test.pointers();
    Call {
        solver,
        a,
        b,
        x,
        lo,
        hi,
        dependency,
    }
}

fn agreeing() -> Agreement {
    Agreement {
        rel: 0.0,
        rel_finite: 0.0,
        same_state: 1.0,
    }
}

// Asserts that `counters` moved exactly as `expected` bumps a fresh set, and no other counter moved.
fn assert_counted(counters: &SolverCounters, expected: impl FnOnce(&SolverCounters)) {
    let wanted = SolverCounters::new();
    expected(&wanted);
    assert_eq!(counters.snapshot(), wanted.snapshot());
}

// A dispatch over the test's own counters and switch.
struct Fixture {
    counters: SolverCounters,
    off: AtomicBool,
    paused: AtomicBool,
}

impl Fixture {
    fn new() -> Self {
        Self {
            counters: SolverCounters::new(),
            off: AtomicBool::new(false),
            paused: AtomicBool::new(false),
        }
    }

    fn dispatch(&self) -> Dispatch<'_> {
        Dispatch {
            counters: &self.counters,
            off: &self.off,
            paused: &self.paused,
        }
    }
}

#[test]
fn safe_mode_answers_with_ours_and_never_asks_the_game() {
    let fixture = Fixture::new();
    let asked = Cell::new(false);
    let answer = fixture.dispatch().answer(
        || Ok(()),
        || {
            asked.set(true);
            false
        },
    );
    assert!(answer);
    assert!(!asked.get());
    assert_counted(&fixture.counters, |c| c.answered.bump());
}

#[test]
fn safe_mode_passes_a_refused_call_to_the_game_and_returns_its_result() {
    let fixture = Fixture::new();
    let dispatch = fixture.dispatch();
    assert!(!dispatch.answer(|| Err(Refusal::OverLimit), || false));
    assert!(dispatch.answer(|| Err(Refusal::Layout(LayoutError::NotSquare)), || true));
    assert!(!dispatch.answer(|| Err(Refusal::Solve(SolveError::NotPositive)), || false));
    assert!(dispatch.answer(|| Err(Refusal::BadDependency), || true));
    assert!(dispatch.answer(|| Err(Refusal::Unavailable), || true));
    assert_counted(&fixture.counters, |c| {
        c.over_limit.bump();
        c.layout(LayoutError::NotSquare).bump();
        c.solve_failed.of(SolveError::NotPositive).bump();
        c.bad_dependency.bump();
        c.unavailable.bump();
        for _ in 0..3 {
            c.game_true_after.bump();
        }
        c.game_false_after.bump();
        c.game_false_after.bump();
    });
}

#[test]
fn a_panic_in_ours_lets_the_game_answer_and_turns_ours_off() {
    let fixture = Fixture::new();
    let dispatch = fixture.dispatch();
    assert!(dispatch.answer(|| panic!("a test panic in our part"), || true));
    assert!(fixture.off.load(Ordering::Relaxed));

    let ran = Cell::new(false);
    assert!(dispatch.answer(
        || {
            ran.set(true);
            Ok(())
        },
        || true
    ));
    assert!(!ran.get(), "ours stays off after a panic");
    assert_counted(&fixture.counters, |c| {
        c.panicked.bump();
        c.skipped_while_off.bump();
        c.game_true_after.bump();
        c.game_true_after.bump();
    });
}

#[test]
fn the_players_switch_lets_the_game_answer_while_off_and_ours_once_on_again() {
    let fixture = Fixture::new();
    let dispatch = fixture.dispatch();
    fixture.paused.store(true, Ordering::Relaxed);
    assert!(dispatch.answer(|| unreachable!("ours is paused"), || true));
    assert!(dispatch.verify(|_| unreachable!("ours is paused"), || true));
    assert!(
        !fixture.off.load(Ordering::Relaxed),
        "the player's switch throws nothing"
    );
    fixture.paused.store(false, Ordering::Relaxed);
    assert!(dispatch.answer(|| Ok(()), || unreachable!("ours answers")));
    assert_counted(&fixture.counters, |c| {
        c.skipped_while_off.bump();
        c.game_true_after.bump();
        c.skipped_while_off.bump();
        c.answered.bump();
    });
}

#[test]
fn verify_mode_returns_the_games_result_and_tells_ours_whether_it_answered() {
    let fixture = Fixture::new();
    let dispatch = fixture.dispatch();
    let told = Cell::new(None);
    assert!(!dispatch.verify(
        |answered| {
            told.set(Some(answered));
            Ok(Verdict::SolvedWhereGameFailed)
        },
        || false
    ));
    assert_eq!(told.get(), Some(false));
    assert!(dispatch.verify(
        |answered| {
            told.set(Some(answered));
            Ok(Verdict::Compared(agreeing()))
        },
        || true
    ));
    assert_eq!(told.get(), Some(true));

    let apart = Agreement {
        rel: 0.5,
        ..agreeing()
    };
    assert!(dispatch.verify(|_| Ok(Verdict::Compared(apart)), || true));
    assert!(dispatch.verify(|_| Err(Refusal::Solve(SolveError::NoConvergence)), || true));
    assert!(!dispatch.verify(|_| Err(Refusal::OverLimit), || false));
    assert_counted(&fixture.counters, |c| {
        c.game_failed.bump();
        c.solved_where_game_failed.bump();
        c.matched.bump();
        c.mismatched.bump();
        c.solve_failed.of(SolveError::NoConvergence).bump();
        c.game_failed.bump();
        c.over_limit.bump();
    });
}

#[test]
fn a_panic_in_verify_mode_keeps_the_games_answer_and_turns_ours_off() {
    let fixture = Fixture::new();
    let dispatch = fixture.dispatch();
    assert!(dispatch.verify(|_| panic!("a test panic in our part"), || true));
    assert!(fixture.off.load(Ordering::Relaxed));
    assert!(dispatch.verify(|_| Ok(Verdict::Compared(agreeing())), || true));
    assert!(!dispatch.verify(|_| Ok(Verdict::SolvedWhereGameFailed), || false));
    assert_counted(&fixture.counters, |c| {
        c.panicked.bump();
        c.skipped_while_off.bump();
        c.game_failed.bump();
        c.skipped_while_off.bump();
    });
}

#[test]
fn ours_writes_the_answer_into_the_games_x() {
    let mut test = TestCall::two_rows();
    let mut call = call_of(&mut test);
    // SAFETY: live test objects over their own memory.
    unsafe { solve_in_place(cpu(), &mut call) }.expect("a solvable problem");
    assert_eq!(test.x(), [1.0, 1.0]);
}

#[test]
fn a_refused_call_leaves_x_as_it_was() {
    let start = [3.0, 4.0];
    let mut test = TestCall::two_rows();
    test.x = TestVector::new(&start);
    test.a.set_shape(2, 1);
    let mut call = call_of(&mut test);
    // SAFETY: live test objects over their own memory.
    let refused = unsafe { solve_in_place(cpu(), &mut call) };
    assert_eq!(refused, Err(Refusal::Layout(LayoutError::NotSquare)));
    assert_eq!(test.x(), start);

    // Unbounded rows start free, so the factor meets A's negative diagonal at once.
    let (lo, hi) = ([-f32::MAX; 2], [f32::MAX; 2]);
    let mut test = TestCall::new(&[-1.0, 0.0, 0.0, -1.0], &[1.0, 1.0], &lo, &hi);
    test.x = TestVector::new(&start);
    let mut call = call_of(&mut test);
    // SAFETY: as above.
    let refused = unsafe { solve_in_place(cpu(), &mut call) };
    assert_eq!(refused, Err(Refusal::Solve(SolveError::NotPositive)));
    assert_eq!(test.x(), start);
}

#[test]
fn a_start_the_game_would_reject_goes_to_the_game_untouched() {
    for start in [[DEFAULT_LIMIT, 0.0], [0.0, -DEFAULT_LIMIT], [f32::NAN, 0.0]] {
        let mut test = TestCall::two_rows();
        test.x = TestVector::new(&start);
        let mut call = call_of(&mut test);
        // SAFETY: live test objects over their own memory.
        let refused = unsafe { solve_in_place(cpu(), &mut call) };
        assert_eq!(refused, Err(Refusal::OverLimit), "{start:?}");
        assert_eq!(test.x()[1].to_bits(), start[1].to_bits(), "{start:?}");
        assert_eq!(test.x()[0].to_bits(), start[0].to_bits(), "{start:?}");
    }

    // Just inside the limit the call is ours, and the start does not affect the answer.
    let mut test = TestCall::two_rows();
    test.x = TestVector::new(&[999.0, -999.0]);
    let mut call = call_of(&mut test);
    // SAFETY: as above.
    unsafe { solve_in_place(cpu(), &mut call) }.expect("a start inside the limit");
    assert_eq!(test.x(), [1.0, 1.0]);
}

#[test]
fn a_dependency_past_the_last_row_is_refused() {
    let mut test = TestCall::two_rows();
    test.dependency = TestArray::new(&[-1, 2]);
    let mut call = call_of(&mut test);
    // SAFETY: live test objects over their own memory.
    let refused = unsafe { solve_in_place(cpu(), &mut call) };
    assert_eq!(refused, Err(Refusal::BadDependency));
}

#[test]
fn verify_compares_ours_with_the_answer_the_game_left_in_x() {
    // The game's answer may lie past the limit; only a start is held to it.
    for (answer, matches) in [([1.0, 1.0], true), ([1.0, 2.0], false), ([1.0, 2e6], false)] {
        let mut test = TestCall::two_rows();
        test.x = TestVector::new(&answer);
        let mut call = call_of(&mut test);
        // SAFETY: live test objects over their own memory.
        let verdict = unsafe { check_beside_game(cpu(), &mut call, true) };
        let Ok(Verdict::Compared(agreement)) = verdict else {
            panic!("{answer:?} was not compared: {verdict:?}");
        };
        assert_eq!(agreement.matches(), matches, "{answer:?}: {agreement:?}");
        assert_eq!(test.x(), answer, "ours never writes the game's x");
    }
}

#[test]
fn verify_counts_a_game_answer_that_is_not_finite_without_comparing_it() {
    for answer in [[f32::NAN, 1.0], [1.0, f32::INFINITY]] {
        let mut test = TestCall::two_rows();
        test.x = TestVector::new(&answer);
        let mut call = call_of(&mut test);
        // SAFETY: live test objects over their own memory.
        let verdict = unsafe { check_beside_game(cpu(), &mut call, true) };
        assert_eq!(verdict, Ok(Verdict::GameNotFinite), "{answer:?}");
    }
}

#[test]
fn verify_solves_what_the_game_failed_unless_the_start_was_past_its_limit() {
    let mut test = TestCall::two_rows();
    test.x = TestVector::new(&[3.0, 4.0]);
    let mut call = call_of(&mut test);
    // SAFETY: live test objects over their own memory.
    let verdict = unsafe { check_beside_game(cpu(), &mut call, false) };
    assert_eq!(verdict, Ok(Verdict::SolvedWhereGameFailed));
    assert_eq!(test.x(), [3.0, 4.0], "ours never writes the game's x");

    let mut test = TestCall::two_rows();
    test.x = TestVector::new(&[0.0, 2e6]);
    let mut call = call_of(&mut test);
    // SAFETY: as above.
    let verdict = unsafe { check_beside_game(cpu(), &mut call, false) };
    assert_eq!(verdict, Err(Refusal::OverLimit));
}

#[test]
fn a_call_that_reenters_the_threads_solver_is_refused() {
    let inner = with_work(cpu(), |_| with_work(cpu(), |_| ()));
    assert_eq!(inner, Some(None));
}

#[test]
fn the_mxcsr_read_has_the_default_controls_on_a_test_thread() {
    assert_eq!(mxcsr() & 0xffc0, 0x1f80);
}

static FAKE_GAME_CALLS: AtomicU32 = AtomicU32::new(0);

// The game's solveMLCP as the test's slot first holds it: counts its calls and answers 5 on every row.
#[allow(clippy::too_many_arguments, reason = "solveMLCP's own signature")]
unsafe extern "C" fn fake_game(
    _this: *mut DantzigSolver,
    _a: *const MatrixX,
    _b: *const VectorX,
    x: *mut VectorX,
    _lo: *const VectorX,
    _hi: *const VectorX,
    _dependency: *const AlignedArray<i32>,
    _iterations: i32,
    _sparsity: usize,
) -> bool {
    FAKE_GAME_CALLS.fetch_add(1, Ordering::Relaxed);
    // SAFETY: the test passes live test objects; x has two floats.
    let x = unsafe { std::slice::from_raw_parts_mut(test_objects::data_of(x), 2) };
    x.fill(5.0);
    true
}

// Calls the function in `slot` with the test call's pointers.
fn call_through(slot: usize, test: &mut TestCall) -> bool {
    // SAFETY: the slot holds the detour, which has solveMLCP's signature.
    let through_slot = unsafe { std::mem::transmute::<usize, SolveMlcpFn>(slot) };
    let p = test.pointers();
    // SAFETY: live test objects over their own memory.
    unsafe { through_slot(p.solver, p.a, p.b, p.x, p.lo, p.hi, p.dependency, 0, 1) }
}

// Calls the function in `slot` on the test solver object's own members, as createMLCPFast's caller does.
fn call_solver_through(slot: usize, solver: &mut TestSolver) -> bool {
    // SAFETY: the slot holds the detour, which has solveMLCP's signature.
    let through_slot = unsafe { std::mem::transmute::<usize, SolveMlcpFn>(slot) };
    let dantzig = solver.dantzig();
    let (a, b, x, lo, hi, dependency) = solver.call();
    // SAFETY: a live test object over its own memory.
    unsafe { through_slot(dantzig, a, b, x, lo, hi, dependency, 0, 1) }
}

// The only test that installs the process-wide hook. It is installed once per process, in full mode, where calls on a
// formed A take the safe path.
#[test]
fn the_installed_slot_answers_with_ours_and_hands_the_rest_to_the_game() {
    let pinned = crate::module::pin_self().expect("the test binary can be pinned");
    let original: SolveMlcpFn = fake_game;
    let mut slot = Box::new(original as usize);
    assert_eq!(answering(), Answering::NotIn, "nothing in the slot yet");
    // SAFETY: a live heap cell holding the fake game's function, standing in for the vtable slot.
    unsafe {
        install(
            &pinned,
            &raw mut *slot,
            original,
            cpu(),
            SolverMode::Full,
            JLevers {
                split: LeverMode::On,
                body: LeverMode::On,
            },
        )
    }
    .expect("the slot held the fake game's function");
    let detour: SolveMlcpFn = solve_mlcp_detour;
    assert_eq!(*slot, detour as usize);
    assert_eq!(answering(), Answering::Answers, "in the slot, in full mode");

    let mut test = TestCall::two_rows();
    assert!(call_through(*slot, &mut test));
    assert_eq!(test.x(), [1.0, 1.0]);
    assert_eq!(FAKE_GAME_CALLS.load(Ordering::Relaxed), 0);

    let mut test = TestCall::two_rows();
    test.a.set_shape(2, 1);
    assert!(call_through(*slot, &mut test));
    assert_eq!(test.x(), [5.0, 5.0]);
    assert_eq!(FAKE_GAME_CALLS.load(Ordering::Relaxed), 1);

    let mut test = TestCall::two_rows();
    test.x = TestVector::new(&[0.0, DEFAULT_LIMIT]);
    assert!(call_through(*slot, &mut test));
    assert_eq!(test.x(), [5.0, 5.0], "a start past the limit is the game's");
    assert_eq!(FAKE_GAME_CALLS.load(Ordering::Relaxed), 2);
    assert!(
        stats::SOLVER.mxcsr().is_some(),
        "the first call noted MXCSR"
    );
    assert_eq!(stats::SOLVER.answered.get(), 1, "the formed A was ours");

    // A recorded A goes to the J-form path, which takes the record.
    let mut solver = TestSolver::new(GAME_CFM);
    let a = solver.a_pointer() as usize;
    let pending = Pending {
        cfm: GAME_CFM,
        contact_rows: CONTACT_ROWS,
    };
    unformed::UNFORMED.record(a, pending).expect("room");
    assert!(call_solver_through(*slot, &mut solver));
    assert_eq!(stats::FULL.j_answered.get(), 1);
    assert_eq!(
        stats::BODY.small.get(),
        1,
        "the body path, on, saw the call and left its five rows to the dense path"
    );
    assert!(!unformed::UNFORMED.contains(a));
    assert_eq!(FAKE_GAME_CALLS.load(Ordering::Relaxed), 2);
    assert!(solver.x().iter().any(|&value| value != 0.0));

    // SAFETY: the slot now holds the detour, not the fake game's function.
    let again = unsafe {
        install(
            &pinned,
            &raw mut *slot,
            original,
            cpu(),
            SolverMode::Full,
            JLevers {
                split: LeverMode::On,
                body: LeverMode::On,
            },
        )
    };
    assert!(
        matches!(again, Err(InstallError::AlreadyInstalled)),
        "{again:?}"
    );
}
