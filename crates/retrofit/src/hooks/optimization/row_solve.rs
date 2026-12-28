//! Runs the row solver's iterations faster, for the physics levels that solve a creation row by row.
//!
//! On the Simple levels the game hands every island of bodies to Bullet's sequential impulse solver, and on Smart it
//! hands over an island with very many contacts. (Bodies without a joint go there on Smart too, separately, for 20
//! iterations in a random order; those solves are left to the game.) The solver visits every row of every joint and
//! contact on each iteration. For a machine of 59 bodies that is 1440 iterations a tick over 3100 rows: 40 ms, where a
//! tick has 25.
//!
//! The solver's vtable slot for all iterations points to `detour`. The game's code still runs the first iteration,
//! since that one may add bodies, and `rows` runs the rest with the same arithmetic.
//!
//! The game runs the whole solve when there are too few iterations to win back the time the layout takes, or when an
//! iteration would do anything `rows` does not: rows in a random order, rolling friction, other row functions, or a
//! joint with a solve function of its own. In check mode the game solves everything and its result is compared with
//! ours.
//!
//! Nothing here logs: each solve bumps counters in `stats`, and the log writer thread reports them.

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem;
use std::sync::OnceLock;

use retrofit_mlcp::Avx2Fma;

use crate::config::LeverMode;
use crate::game::build::RowSolveSites;
use crate::game::bullet::row_solver::{IterationsFn, RowSolver, SolveCall, SolverInfo, Turns};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::slot;
use crate::speed_up;
use crate::stats::{self, RowSolveCounters};

mod rows;
#[cfg(test)]
mod tests;

use rows::Rows;

/// Below this many iterations the layout costs more than it saves. Break-even was 12 on a solve of 3000 rows.
const MIN_TURNS: i32 = 16;

struct Hook {
    iterations: IterationsFn,
    /// Addresses of the game's two row functions whose arithmetic `rows` repeats.
    both_limits: usize,
    lower_limit: usize,
    cpu: Avx2Fma,
    mode: LeverMode,
}

// Set once, before the vtable slot is swapped.
static HOOK: OnceLock<Hook> = OnceLock::new();

thread_local! {
    static ROWS: RefCell<Rows> = RefCell::default();
}

/// Swaps the solver's vtable slot for the detour, which `_pinned` keeps loaded for good. `mode` is on or check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`.
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &RowSolveSites,
    cpu: Avx2Fma,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let iterations = address(sites.iterations.rva)?;
    let hook = Hook {
        // SAFETY: discovery matched the function's whole body, and it has this signature.
        iterations: unsafe { mem::transmute::<usize, IterationsFn>(iterations) },
        both_limits: address(sites.both_limits.rva)?,
        lower_limit: address(sites.lower_limit.rva)?,
        cpu,
        mode,
    };
    let slot = address(sites.slot_rva)?;
    HOOK.set(hook).map_err(|_| InstallError::AlreadyInstalled)?;
    // SAFETY: the caller's contract. The slot is in the exe's image, which stays mapped, and the detour has the
    // signature of the function it replaces.
    unsafe {
        slot::swap(
            slot as *mut usize,
            iterations,
            detour as IterationsFn as usize,
        )
    }
    .map_err(InstallError::at("the row solver's slot"))
}

// # Safety
// Called by the game through the solver's vtable, with the solver set up for these arguments.
unsafe extern "C-unwind" fn detour(
    solver: *mut RowSolver,
    objects: *mut *mut c_void,
    object_count: i32,
    manifolds: *mut *mut c_void,
    manifold_count: i32,
    joints: *mut *mut c_void,
    joint_count: i32,
    info: *const SolverInfo,
    drawer: *mut c_void,
) -> f32 {
    // Set before the slot was swapped. Without the game's function no contact would hold.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    let call = SolveCall {
        solver,
        objects,
        object_count,
        manifolds,
        manifold_count,
        joints,
        joint_count,
        info,
        drawer,
    };
    // SAFETY: the game's own arguments.
    unsafe { answer(hook, &call, speed_up::lever(hook.mode), &stats::ROW_SOLVE) }
}

/// Runs one solve's iterations. Returns 0, as the game's function does.
///
/// # Safety
/// `call` is a call of the game's iterations function, `hook.iterations`, on a solver only this thread uses.
unsafe fn answer(
    hook: &Hook,
    call: &SolveCall,
    mode: LeverMode,
    counters: &RowSolveCounters,
) -> f32 {
    // SAFETY: the caller's contract.
    let game = || unsafe { call.run(hook.iterations) };
    if mode == LeverMode::Off {
        return game();
    }
    // SAFETY: the caller's contract.
    let turns = unsafe { call.turns() };
    if turns.all < MIN_TURNS {
        counters.short.bump();
        return game();
    }
    // SAFETY: the caller's contract.
    if !unsafe { call.is_plain(hook.both_limits, hook.lower_limit) } {
        counters.left.bump();
        return game();
    }
    // SAFETY: the caller's contract. The game's function starts with the same two calls.
    let residual = unsafe {
        call.split_impulse();
        call.iterate(0)
    };
    if turns.end_at(residual) {
        counters.short.bump();
        return 0.0;
    }
    ROWS.with_borrow_mut(|rows| {
        // SAFETY: the caller's contract. Nothing else uses the solver until this returns; `the_game_goes_on` below runs
        // after this borrow has ended.
        let Some(mut solve) = (unsafe { call.solve() }) else {
            counters.left.bump();
            // SAFETY: the caller's contract.
            unsafe { the_game_goes_on(call, &turns) };
            return;
        };
        rows.load(&solve);
        counters.solves.bump();
        counters
            .rows
            .add((solve.joints.len() + solve.contacts.len() + solve.frictions.len()) as u64);
        let residual = rows.run(hook.cpu, 1, &turns);
        if mode == LeverMode::On {
            rows.store(&mut solve);
            // SAFETY: the caller's contract.
            unsafe { call.leave(residual) };
            return;
        }
        // SAFETY: the caller's contract. `solve` is borrowed from the solver again after the game's iterations.
        let same = unsafe {
            let theirs = the_game_goes_on(call, &turns);
            theirs == residual && call.solve().is_some_and(|solve| rows.equal(&solve))
        };
        if same {
            counters.equal.bump();
        } else {
            counters.differed.bump();
        }
    });
    0.0
}

// Runs the game's iterations after the first, one at a time as its function does. Returns the last residual.
//
// # Safety
// As for `answer`; the first iteration is done and did not end the solve.
unsafe fn the_game_goes_on(call: &SolveCall, turns: &Turns) -> f32 {
    let mut residual = 0.0;
    for turn in 1..turns.all {
        // SAFETY: the caller's contract.
        residual = unsafe { call.iterate(turn) };
        if turns.end_at(residual) {
            break;
        }
    }
    residual
}
