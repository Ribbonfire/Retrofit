use std::arch::x86_64::*;
use std::cell::Cell;

use super::*;
use crate::game::bullet::row_solver::test_solver::{Arrays, BOTH_LIMITS, LOWER_LIMIT};
use crate::game::bullet::row_solver::{
    ITERATION_SLOT, ITERATIONS_SLOT, IterationFn, SPLIT_IMPULSE_SLOT, SolverBody, SolverRow,
};
use crate::hooks::optimization::test_choices::Choices;

thread_local! {
    /// Calls of the model's iterations function, of its split impulse, and of its single iteration.
    static CALLS: Cell<[usize; 3]> = const { Cell::new([0; 3]) };
    /// The iteration in which the model gets one velocity slightly wrong.
    static OFF_AT: Cell<i32> = const { Cell::new(-1) };
    /// The solver's body count is one too low between the model's first two iterations.
    static LOSES_A_BODY: Cell<bool> = const { Cell::new(false) };
}

fn count(at: usize) {
    let mut calls = CALLS.get();
    calls[at] += 1;
    CALLS.set(calls);
}

// The game's two row functions, after their disassembly; `lower` picks the one without the upper limit. Returns the
// residual.
//
// # Safety
// The CPU has AVX2 and FMA, and `row` names bodies in `bodies`.
#[target_feature(enable = "avx2,fma")]
unsafe fn model_row(bodies: *mut SolverBody, row: *mut SolverRow, lower: bool) -> f32 {
    // SAFETY: the caller's contract.
    unsafe {
        let r = &mut *row;
        let load = |at: &[f32]| _mm_loadu_ps(at.as_ptr());
        let (a, b) = (bodies.add(r.body_a as usize), bodies.add(r.body_b as usize));
        let speed = |angular: &[f32; 4], normal: &[f32; 4], body: *mut SolverBody| {
            _mm_add_ps(
                _mm_dp_ps::<0x7f>(load(angular), load(&(&(*body).change)[4..])),
                _mm_dp_ps::<0x7f>(load(normal), load(&(&(*body).change)[..4])),
            )
        };
        let diagonal = _mm_set1_ps(r.inverse_diagonal);
        let had = load(&r.impulse);
        let mut change = _mm_set1_ps(r.rhs - r.cfm * r.impulse[0]);
        change = _mm_fnmadd_ps(speed(&r.angular_a, &r.normal_a, a), diagonal, change);
        change = _mm_fnmadd_ps(speed(&r.angular_b, &r.normal_b, b), diagonal, change);
        let sum = _mm_add_ps(had, change);
        let (low, high) = (_mm_set1_ps(r.low), _mm_set1_ps(r.high));
        let (above, below) = (_mm_cmplt_ps(low, sum), _mm_cmplt_ps(sum, high));
        let mut impulse = sum;
        if !lower {
            change = _mm_blendv_ps(_mm_sub_ps(high, had), change, below);
            impulse = _mm_blendv_ps(high, impulse, below);
        }
        change = _mm_blendv_ps(_mm_sub_ps(low, had), change, above);
        _mm_storeu_ps(r.impulse.as_mut_ptr(), _mm_blendv_ps(low, impulse, above));
        for (body, normal, turn) in [(a, &r.normal_a, &r.turn_a), (b, &r.normal_b, &r.turn_b)] {
            let body = &mut *body;
            let gives = _mm_mul_ps(load(normal), load(&body.inverse_mass));
            let (moves, turns) = body.change.split_at_mut(4);
            _mm_storeu_ps(moves.as_mut_ptr(), _mm_fmadd_ps(gives, change, load(moves)));
            _mm_storeu_ps(
                turns.as_mut_ptr(),
                _mm_fmadd_ps(load(turn), change, load(turns)),
            );
        }
        _mm_cvtss_f32(change) / r.inverse_diagonal
    }
}

// The game's single iteration, after its disassembly, over the arrays in their own order.
unsafe extern "C-unwind" fn model_iteration(
    solver: *mut RowSolver,
    turn: i32,
    _: *mut *mut c_void,
    _: i32,
    _: *mut *mut c_void,
    _: i32,
    _: *mut *mut c_void,
    _: i32,
    info: *const SolverInfo,
    _: *mut c_void,
) -> f32 {
    count(2);
    if LOSES_A_BODY.get() && turn == 1 {
        // SAFETY: the test's live solver, here and at the end of the function.
        unsafe { (*solver).count_bodies(1) };
    }
    let call = call_of(solver, info, &mut []);
    let mut worst = 0.0f32;
    // `maxss`: a NaN residual keeps the largest so far.
    let mut see = |residual: f32| {
        if residual * residual > worst {
            worst = residual * residual;
        }
    };
    // SAFETY: the test's live solver; the tests that get here checked the CPU.
    unsafe {
        let turns = call.turns();
        let solve = call.solve().expect("the test's rows name its bodies");
        let bodies = solve.bodies.as_mut_ptr();
        for row in solve.joints.iter_mut().filter(|row| turn < row.iterations) {
            see(model_row(bodies, row, false));
        }
        if turn < turns.contacts {
            for row in &mut *solve.contacts {
                see(model_row(bodies, row, true));
            }
            for row in &mut *solve.frictions {
                let pushed = solve.contacts[row.contact as usize].impulse[0];
                if pushed > 0.0 {
                    (row.low, row.high) = (-(pushed * row.friction), pushed * row.friction);
                    see(model_row(bodies, row, false));
                }
            }
        }
        if turn == OFF_AT.get() {
            (*bodies).change[0] += 1.0;
        }
        if LOSES_A_BODY.get() && turn == 0 {
            (*solver).count_bodies(-1);
        }
    }
    worst
}

unsafe extern "C-unwind" fn model_split(
    _: *mut RowSolver,
    _: *mut *mut c_void,
    _: i32,
    _: *mut *mut c_void,
    _: i32,
    _: *mut *mut c_void,
    _: i32,
    _: *const SolverInfo,
    _: *mut c_void,
) -> f32 {
    count(1);
    0.0
}

// The game's iterations function: the split impulse, then iterations until the count or a small enough residual ends
// them.
unsafe extern "C-unwind" fn model_iterations(
    solver: *mut RowSolver,
    _: *mut *mut c_void,
    _: i32,
    _: *mut *mut c_void,
    _: i32,
    _: *mut *mut c_void,
    _: i32,
    info: *const SolverInfo,
    _: *mut c_void,
) -> f32 {
    count(0);
    let call = call_of(solver, info, &mut []);
    // SAFETY: the test's live solver.
    unsafe {
        call.split_impulse();
        let turns = call.turns();
        for turn in 0..turns.all {
            if turns.end_at(call.iterate(turn)) {
                break;
            }
        }
    }
    0.0
}

fn vtable() -> [usize; 14] {
    let mut slots = [0; 14];
    slots[SPLIT_IMPULSE_SLOT] = model_split as IterationsFn as usize;
    slots[ITERATION_SLOT] = model_iteration as IterationFn as usize;
    slots[ITERATIONS_SLOT] = model_iterations as IterationsFn as usize;
    slots
}

fn call_of(
    solver: *mut RowSolver,
    info: *const SolverInfo,
    joints: &mut [*mut c_void],
) -> SolveCall {
    SolveCall {
        solver,
        objects: std::ptr::null_mut(),
        object_count: 0,
        manifolds: std::ptr::null_mut(),
        manifold_count: 0,
        joints: joints.as_mut_ptr(),
        joint_count: joints.len() as i32,
        info,
        drawer: std::ptr::null_mut(),
    }
}

// A pile of bodies, the last one fixed: joints between them, contacts that push up to a limit or not at all, and one
// friction row per contact.
fn pile(choices: &mut Choices, bodies: usize, joints: usize, contacts: usize) -> Arrays {
    let fixed = bodies - 1;
    let mut held: Vec<SolverBody> = (0..fixed)
        .map(|_| {
            let change = std::array::from_fn(|at| {
                if at % 4 == 3 {
                    0.0
                } else {
                    choices.float(-1.0, 1.0)
                }
            });
            SolverBody::with(change, choices.float(0.01, 1.0))
        })
        .collect();
    held.push(SolverBody::with([0.0; 8], 0.0));
    let row = |choices: &mut Choices| {
        let a = choices.below(fixed);
        let b = (a + 1 + choices.below(fixed)) % bodies;
        let mut row = SolverRow::between(a as i32, b as i32);
        let vector = |choices: &mut Choices, size: f32| -> [f32; 4] {
            std::array::from_fn(|at| {
                if at == 3 {
                    0.0
                } else {
                    choices.float(-size, size)
                }
            })
        };
        row.normal_a = vector(choices, 1.0);
        row.normal_b = row.normal_a.map(|value| -value);
        row.angular_a = vector(choices, 2.0);
        row.angular_b = vector(choices, 2.0);
        row.turn_a = row.angular_a.map(|value| value * 0.3);
        if b == fixed {
            row.turn_b = [0.0; 4];
        } else {
            row.turn_b = row.angular_b.map(|value| value * 0.2);
        }
        row.inverse_diagonal = choices.float(0.05, 0.4);
        row.rhs = choices.float(-0.5, 0.5);
        row.cfm = choices.pick(&[0.0, 0.0, 0.001]);
        row
    };
    let joint_rows: Vec<SolverRow> = (0..joints)
        .map(|_| {
            let mut joint = row(choices);
            let reach = choices.pick(&[0.01, 0.5, 1.0e10]);
            (joint.low, joint.high) = (-reach, reach);
            joint.iterations = choices.pick(&[20, 60, 60, 60]);
            joint
        })
        .collect();
    let contact_rows: Vec<SolverRow> = (0..contacts)
        .map(|_| {
            let mut contact = row(choices);
            contact.impulse = [choices.pick(&[0.0, 0.0, 0.2]); 4];
            contact
        })
        .collect();
    let friction_rows: Vec<SolverRow> = (0..contacts)
        .map(|at| {
            let mut friction = row(choices);
            friction.contact = at as i32;
            friction.friction = choices.float(0.1, 1.0);
            friction
        })
        .collect();
    let order = |rows: usize| (0..rows as i32).collect();
    Arrays {
        bodies: held,
        joints: joint_rows,
        contacts: contact_rows,
        frictions: friction_rows,
        orders: [order(joints), order(contacts), order(contacts)],
    }
}

fn hook(mode: LeverMode) -> Option<Hook> {
    Some(Hook {
        iterations: model_iterations,
        both_limits: BOTH_LIMITS,
        lower_limit: LOWER_LIMIT,
        cpu: Avx2Fma::detect()?,
        mode,
    })
}

struct Answered {
    arrays: Arrays,
    residual: f32,
    calls: [usize; 3],
    counters: RowSolveCounters,
}

// Calls `answer` once on a copy of `arrays`, with 60 iterations for the joints.
fn answered(mode: LeverMode, arrays: &Arrays, info: &SolverInfo) -> Option<Answered> {
    answered_with(mode, arrays, info, 60, &mut [])
}

fn answered_with(
    mode: LeverMode,
    arrays: &Arrays,
    info: &SolverInfo,
    most: i32,
    joints: &mut [*mut c_void],
) -> Option<Answered> {
    let hook = hook(mode)?;
    let (mut arrays, vtable) = (arrays.clone(), vtable());
    let mut solver = RowSolver::over(&mut arrays, &vtable, most);
    let counters = RowSolveCounters::new();
    CALLS.set([0; 3]);
    // SAFETY: a live solver only this test uses, over the model of the game's functions.
    let answer = unsafe {
        let call = call_of(&raw mut solver, info, joints);
        answer(&hook, &call, hook.mode, &counters)
    };
    assert_eq!(answer, 0.0);
    Some(Answered {
        arrays,
        residual: solver.residual(),
        calls: CALLS.get(),
        counters,
    })
}

// Every value a solve writes, as bits, ignoring the sign of zeros.
fn values(arrays: &Arrays) -> Vec<u32> {
    let rows = [&arrays.joints, &arrays.contacts, &arrays.frictions];
    let of_rows = rows.into_iter().flatten().flat_map(|row| {
        row.impulse
            .into_iter()
            .chain([row.low, row.high, row.friction, row.rhs])
    });
    arrays
        .bodies
        .iter()
        .flat_map(|body| body.change)
        .chain(of_rows)
        .map(|value| if value == 0.0 { 0 } else { value.to_bits() })
        .collect()
}

#[test]
fn every_solve_ends_with_the_values_of_the_game_s_iterations() {
    let mut choices = Choices::new(0x5eed);
    for case in 0..60 {
        let (bodies, joints) = (3 + choices.below(12), choices.below(40));
        let contacts = choices.below(60);
        let arrays = pile(&mut choices, bodies, joints, contacts);
        let info = SolverInfo::with(choices.pick(&[10, 40, 60]), 0x100, 0.0);
        let Some(game) = answered(LeverMode::Off, &arrays, &info) else {
            return;
        };
        let ours = answered(LeverMode::On, &arrays, &info).expect("the CPU is the same");
        assert_eq!(values(&ours.arrays), values(&game.arrays), "case {case}");
        assert_eq!(
            ours.residual.to_bits(),
            game.residual.to_bits(),
            "case {case}"
        );
        assert_eq!(game.calls[0], 1);
        // Only the split impulse and the first iteration run the game's code.
        assert_eq!(ours.calls, [0, 1, 1]);
        assert_ne!(values(&game.arrays), values(&arrays), "case {case}");
    }
}

#[test]
fn a_solve_ends_at_the_same_iteration_as_the_game_s() {
    let mut choices = Choices::new(7);
    let mut ended_early = 0;
    for _ in 0..40 {
        let arrays = pile(&mut choices, 6, 4, 5);
        let info = SolverInfo::with(60, 0x100, choices.pick(&[1.0e-3, 1.0e-6, 0.05]));
        let Some(game) = answered(LeverMode::Off, &arrays, &info) else {
            return;
        };
        let ours = answered(LeverMode::On, &arrays, &info).expect("the CPU is the same");
        ended_early += usize::from((2..60).contains(&game.calls[2]));
        assert_eq!(values(&ours.arrays), values(&game.arrays));
        assert_eq!(ours.residual.to_bits(), game.residual.to_bits());
    }
    assert!(ended_early > 10, "{ended_early}");
}

#[test]
fn values_that_are_not_numbers_spread_as_in_the_game() {
    let mut choices = Choices::new(99);
    for _ in 0..20 {
        let mut arrays = pile(&mut choices, 5, 6, 8);
        arrays.joints[choices.below(6)].rhs = choices.pick(&[f32::NAN, f32::INFINITY]);
        arrays.bodies[0].change[1] = choices.pick(&[0.5, f32::NAN]);
        let info = SolverInfo::with(60, 0x100, 0.0);
        let Some(checked) = answered(LeverMode::Check, &arrays, &info) else {
            return;
        };
        let counted = &checked.counters;
        assert_eq!((counted.equal.get(), counted.differed.get()), (1, 0));
    }
}

#[test]
fn check_mode_leaves_the_game_s_result_and_counts_one_that_is_not_ours() {
    let mut choices = Choices::new(3);
    let arrays = pile(&mut choices, 8, 20, 30);
    let info = SolverInfo::with(60, 0x100, 0.0);
    for (off_at, equal, differed) in [(-1, 1, 0), (59, 0, 1)] {
        OFF_AT.set(off_at);
        let game = answered(LeverMode::Off, &arrays, &info);
        let checked = answered(LeverMode::Check, &arrays, &info);
        OFF_AT.set(-1);
        let (Some(game), Some(checked)) = (game, checked) else {
            return;
        };
        assert_eq!(values(&checked.arrays), values(&game.arrays));
        assert_eq!(checked.calls, [0, 1, 60]);
        let counted = &checked.counters;
        assert_eq!(
            (counted.equal.get(), counted.differed.get()),
            (equal, differed)
        );
        assert_eq!((counted.solves.get(), counted.rows.get()), (1, 80));
    }
}

#[test]
fn few_iterations_and_all_that_is_not_plain_rows_stay_the_game_s() {
    let mut choices = Choices::new(11);
    let arrays = pile(&mut choices, 6, 5, 7);
    let plain = SolverInfo::with(60, 0x100, 0.0);
    let whole = |answered: &Answered| {
        let counted = &answered.counters;
        assert_eq!(answered.calls[0], 1, "the game's function ran");
        assert_eq!(counted.solves.get(), 0);
        (counted.short.get(), counted.left.get())
    };
    let few = SolverInfo::with(15, 0x100, 0.0);
    let Some(short) = answered_with(LeverMode::On, &arrays, &few, 0, &mut []) else {
        return;
    };
    assert_eq!(whole(&short), (1, 0));
    // Random order, and friction solved right after each contact.
    for mode in [0x101, 0x300] {
        let info = SolverInfo::with(60, mode, 0.0);
        let left = answered(LeverMode::On, &arrays, &info).expect("the CPU is the same");
        assert_eq!(whole(&left), (0, 1), "mode {mode:#x}");
    }
    let mut turned = arrays.clone();
    turned.orders[1].swap(2, 3);
    let left = answered(LeverMode::On, &turned, &plain).expect("the CPU is the same");
    assert_eq!(whole(&left), (0, 1));
}

#[test]
fn a_joint_with_a_solve_of_its_own_stays_the_game_s_unless_it_is_off() {
    /// A joint up to its enabled byte at +0x1c.
    #[repr(C)]
    struct Joint {
        vtable: *const usize,
        _type: [u32; 5],
        enabled: u8,
    }
    let mut choices = Choices::new(12);
    let arrays = pile(&mut choices, 6, 5, 7);
    let info = SolverInfo::with(60, 0x100, 0.0);
    let (returns, works) = ([0xc2_u8, 0, 0], [0x48_u8, 0x83, 0xec]);
    for (code, enabled, solved) in [(&returns, 1, 1), (&works, 1, 0), (&works, 0, 1)] {
        let slots = [0, 0, 0, 0, 0, code.as_ptr() as usize];
        let mut joint = Joint {
            vtable: slots.as_ptr(),
            _type: [0; 5],
            enabled,
        };
        let joints = &mut [(&raw mut joint).cast()];
        let Some(answered) = answered_with(LeverMode::On, &arrays, &info, 60, joints) else {
            return;
        };
        let counted = &answered.counters;
        assert_eq!(
            (counted.solves.get(), counted.left.get()),
            (solved, 1 - solved)
        );
    }
}

#[test]
fn a_solve_refused_after_the_first_iteration_is_the_game_s_to_its_end() {
    let arrays = pile(&mut Choices::new(22), 6, 5, 7);
    let info = SolverInfo::with(60, 0x100, 0.0);
    let Some(game) = answered(LeverMode::Off, &arrays, &info) else {
        return;
    };
    for mode in [LeverMode::On, LeverMode::Check] {
        LOSES_A_BODY.set(true);
        let left = answered(mode, &arrays, &info);
        LOSES_A_BODY.set(false);
        let left = left.expect("the processor was there a moment ago");
        assert_eq!(values(&left.arrays), values(&game.arrays));
        assert_eq!(left.residual.to_bits(), game.residual.to_bits());
        let counted = [&left.counters.solves, &left.counters.left].map(|counter| counter.get());
        assert_eq!(counted, [0, 1]);
    }
}

#[test]
fn a_row_that_names_a_body_that_is_not_there_is_never_solved_by_ours() {
    let mut choices = Choices::new(21);
    let mut arrays = pile(&mut choices, 6, 5, 7);
    arrays.contacts[3].body_b = 6;
    let info = SolverInfo::with(60, 0x100, 0.0);
    let vtable = vtable();
    let solver = RowSolver::over(&mut arrays, &vtable, 60);
    let call = call_of((&raw const solver).cast_mut(), &info, &mut []);
    // SAFETY: a live solver only this test uses.
    assert!(unsafe { call.solve() }.is_none());
    arrays.contacts[3].body_b = 5;
    // SAFETY: as above.
    assert!(unsafe { call.solve() }.is_some());
    arrays.frictions[0].contact = -1;
    // SAFETY: as above.
    assert!(unsafe { call.solve() }.is_none());
}
