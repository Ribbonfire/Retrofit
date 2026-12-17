//! Replaces btDantzigSolver::solveMLCP through its vtable slot.
//!
//! In safe mode our exact solver answers the game's call, and the game's own solver takes every call ours refuses. In
//! verify mode the game's solver answers every call and ours runs afterwards on the same arguments: compared with the
//! game's answer when it gave one, and counted as solved or refused when it failed. In full mode a call whose A the
//! formation left unformed is answered from the J-form (`full`): in body space (`body`), else part by part where its
//! blocks fall into independent parts (`split`), else whole. A call on a formed A takes the safe path.
//!
//! The game's solver rejects every call that starts from an x at or past its acceptable limit, whatever the solve
//! would give (`bullet::accepts_start`). Safe mode hands those calls to it, so they end exactly as they would without
//! Retrofit.
//!
//! A panic in our part of a call turns that part off for the rest of the session, and the game's solver then answers
//! alone. Nothing here logs: each call bumps counters in `stats`, and the log writer thread reports them.

use std::arch::asm;
use std::cell::RefCell;
use std::panic::{self, AssertUnwindSafe};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use retrofit_mlcp::{
    Agreement, Avx2Fma, Block, BodySolver, Dense, JForm, JScratch, Parts, Problem, ProblemError,
    SolveError, Solver,
};

use super::{formation, unformed};
use crate::config::{LeverMode, SolverMode};
use crate::game::bullet::{
    self, AlignedArray, DantzigSolver, LayoutError, MatrixX, SolveArgs, SolveMlcpFn, VectorX,
};
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::slot;
use crate::speed_up;
use crate::stats::{self, SolverCounters};

mod body;
mod full;
mod split;

pub(crate) use body::MIN_ROWS as BODY_MIN_ROWS;

struct Hook {
    original: SolveMlcpFn,
    cpu: Avx2Fma,
    mode: SolverMode,
    /// The levers used only by full mode's J-form path.
    levers: JLevers,
}

/// The modes of the J-form path's two levers: the body-space solve, and the split behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JLevers {
    pub split: LeverMode,
    pub body: LeverMode,
}

// Set once, before the vtable slot points at the detour.
static HOOK: OnceLock<Hook> = OnceLock::new();
// Set once the slot points at the detour; HOOK stays set even if the swap fails.
static IN_SLOT: AtomicBool = AtomicBool::new(false);
// Set by the first panic in our part of a call, or by the kill switch.
static OFF: AtomicBool = AtomicBool::new(false);

thread_local! {
    // Each physics thread's solver and the buffers verify mode and the J-form path use. They grow to the largest
    // problem the thread has seen; after that a call allocates nothing.
    static WORK: RefCell<Option<Work>> = const { RefCell::new(None) };
}

struct Work {
    solver: Solver,
    ours: Vec<f32>,
    jscratch: JScratch,
    blocks: Vec<Block>,
    parts: Parts,
    body: BodySolver,
    /// The body path's answer in check mode, kept beside the dense path's answer in the game's x.
    body_x: Vec<f32>,
}

/// Points btDantzigSolver's solveMLCP vtable slot at the detour, which `_pinned` keeps loaded for good.
///
/// # Safety
/// `slot` is that vtable slot in the loaded exe, and `original` is the game's solveMLCP, which discovery found the
/// slot holding.
pub unsafe fn install(
    _pinned: &Pinned,
    slot: *mut usize,
    original: SolveMlcpFn,
    cpu: Avx2Fma,
    mode: SolverMode,
    levers: JLevers,
) -> Result<(), InstallError> {
    HOOK.set(Hook {
        original,
        cpu,
        mode,
        levers,
    })
    .map_err(|_| InstallError::AlreadyInstalled)?;
    // SAFETY: the caller's contract: a slot in the exe's image, which stays mapped, holding `original`; the detour has
    // the same signature, so every call through the slot stays well-formed.
    unsafe { slot::swap(slot, original as usize, detour_address()) }
        .map_err(InstallError::at("the solveMLCP slot"))?;
    IN_SLOT.store(true, Ordering::Relaxed);
    Ok(())
}

/// What the detour does with the game's solveMLCP calls, not counting the player's switch (`speed_up::state` combines
/// the two).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answering {
    /// The hook is in the slot and answers.
    Answers,
    /// The hook is in the slot in verify mode: the game's solver answers every call.
    Verify,
    /// Turned off by a panic in our code or by the kill switch.
    Stopped,
    /// The hook never went into the slot.
    NotIn,
}

pub fn answering() -> Answering {
    if !IN_SLOT.load(Ordering::Relaxed) {
        Answering::NotIn
    } else if OFF.load(Ordering::Relaxed) {
        Answering::Stopped
    } else if HOOK
        .get()
        .is_some_and(|hook| hook.mode == SolverMode::Verify)
    {
        Answering::Verify
    } else {
        Answering::Answers
    }
}

/// Turns our solver path off for the rest of the session, as a panic does (used by the kill switch): both the
/// formation skip and the solver. Another thread may see the two stores in either order; either way, a call that finds
/// A left unformed by our skip while the solver is off returns false, and Bullet falls back to its own solver, as after
/// a panic.
pub fn turn_off() {
    formation::SKIPPING_OFF.store(true, Ordering::Relaxed);
    OFF.store(true, Ordering::Relaxed);
}

/// What `install` puts in the slot.
pub fn detour_address() -> usize {
    let detour: SolveMlcpFn = solve_mlcp_detour;
    detour as usize
}

#[allow(clippy::too_many_arguments, reason = "solveMLCP's own signature")]
unsafe extern "C" fn solve_mlcp_detour(
    this: *mut DantzigSolver,
    a: *const MatrixX,
    b: *const VectorX,
    x: *mut VectorX,
    lo: *const VectorX,
    hi: *const VectorX,
    dependency: *const AlignedArray<i32>,
    iterations: i32,
    sparsity: usize,
) -> bool {
    let Some(hook) = HOOK.get() else {
        // The slot points here only once HOOK is set. Without the game's solver nothing can answer; false sends
        // Bullet to its own fallback solver.
        return false;
    };
    #[cfg(feature = "forced-fault")]
    crate::crash::forced::fault_first_call();
    stats::SOLVER.note_mxcsr(mxcsr);
    // SAFETY: the game's solveMLCP, called with exactly the arguments the game passed.
    let game =
        || unsafe { (hook.original)(this, a, b, x, lo, hi, dependency, iterations, sparsity) };
    let mut call = Call {
        solver: this,
        a,
        b,
        x,
        lo,
        hi,
        dependency,
    };
    let dispatch = Dispatch {
        counters: &stats::SOLVER,
        off: &OFF,
        paused: &speed_up::PAUSED,
    };
    let cpu = hook.cpu;
    // Both arms read the pointers the game passed while its thread is inside this call. That the arrays belong to this
    // call alone is an assumption about the game: each Bullet solver passes its own btMLCPSolver members, and the
    // overlap check refuses an x that shares memory with an input.
    match hook.mode {
        // SAFETY: as above.
        SolverMode::Safe => dispatch.answer(|| unsafe { solve_in_place(cpu, &mut call) }, game),
        // SAFETY: as above; our solver reads x only after the game's solver returned, and never writes it.
        SolverMode::Verify => dispatch.verify(
            |answered| unsafe { check_beside_game(cpu, &mut call, answered) },
            game,
        ),
        SolverMode::Full => {
            let full = full::FullDispatch {
                dispatch,
                counters: &stats::FULL,
                table: &unformed::UNFORMED,
                skipping_off: &formation::SKIPPING_OFF,
            };
            let levers = full::Levers {
                body: body::BodyLever {
                    mode: hook.levers.body,
                    counters: &stats::BODY,
                    min_rows: body::MIN_ROWS,
                },
                split: split::SplitLever {
                    mode: hook.levers.split,
                    counters: &stats::SPLIT,
                },
            };
            match full.take(a) {
                // SAFETY: as above.
                None => full.formed(|| unsafe { solve_in_place(cpu, &mut call) }, game),
                // SAFETY: as above. A record holds the m_A of a btMLCPSolver whose formation was skipped, and the
                // J-form read at that formation stays unchanged until the solver's next formation, after this call.
                Some(pending) => full.unformed(
                    || unsafe { full::solve_unformed(cpu, &mut call, pending, levers) },
                    game,
                ),
            }
        }
    }
}

// The calling thread's SSE control and status register.
fn mxcsr() -> u32 {
    let mut value = 0u32;
    // SAFETY: stmxcsr stores the register into the four bytes it is given and changes nothing else.
    unsafe {
        asm!("stmxcsr [{}]", in(reg) &raw mut value, options(nostack, preserves_flags));
    }
    value
}

/// Why our solver did not take a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refusal {
    /// The call starts from an x the game's solver never accepts.
    OverLimit,
    Layout(LayoutError),
    BadDependency,
    Solve(SolveError),
    Unavailable,
}

impl From<ProblemError> for Refusal {
    fn from(error: ProblemError) -> Self {
        match error {
            ProblemError::BadDependency { .. } => Self::BadDependency,
            // read_args has already checked that every vector has A's row count.
            ProblemError::LengthMismatch { .. } => Self::Layout(LayoutError::VectorSize),
        }
    }
}

/// What our solver made of a call in verify mode.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Verdict {
    /// The game's solver answered, and ours was measured against its answer.
    Compared(Agreement),
    /// The game's solver returned a non-finite value: its NaN check compiles to an equality compare that NaN passes,
    /// so nothing stops one. Nothing is compared; safe mode would have written our answer or refused.
    GameNotFinite,
    /// The game's solver failed, and ours found an answer.
    SolvedWhereGameFailed,
}

// Sends each call to our solver or the game's and counts how it ended. The counters, the switch a panic sets and the
// player's switch are passed in so tests can use their own.
struct Dispatch<'a> {
    counters: &'a SolverCounters,
    off: &'a AtomicBool,
    /// The player's switch (`speed_up`). While it is set the game's solver answers, as when off, but nothing is turned
    /// off and an unformed A is still left to our solver (`full`).
    paused: &'a AtomicBool,
}

impl Dispatch<'_> {
    // Safe mode: `ours` answers into the game's x, otherwise `game` answers the call.
    fn answer(
        &self,
        ours: impl FnOnce() -> Result<(), Refusal>,
        game: impl FnOnce() -> bool,
    ) -> bool {
        if self.stood_down() {
            self.counters.skipped_while_off.bump();
            return self.pass_to_game(game);
        }
        // Unwind safety: our solver writes the game's x only as the solve's last step, after which nothing can panic,
        // so a panic leaves x as the game passed it. The panic turns our path off before this thread returns, so the
        // half-used solver is never called again.
        match panic::catch_unwind(AssertUnwindSafe(ours)) {
            Ok(Ok(())) => {
                self.counters.answered.bump();
                true
            }
            Ok(Err(refusal)) => {
                self.count(refusal);
                self.pass_to_game(game)
            }
            Err(_) => {
                self.turn_off();
                self.pass_to_game(game)
            }
        }
    }

    // Verify mode: `game` answers, then `ours` is told whether it did and checks the call. The game's result is
    // returned unchanged.
    fn verify(
        &self,
        ours: impl FnOnce(bool) -> Result<Verdict, Refusal>,
        game: impl FnOnce() -> bool,
    ) -> bool {
        let answered = game();
        if !answered {
            self.counters.game_failed.bump();
        }
        if self.stood_down() {
            self.counters.skipped_while_off.bump();
            return answered;
        }
        // Unwind safety: our solver writes nothing the game reads, and a panic turns it off as in safe mode.
        match panic::catch_unwind(AssertUnwindSafe(|| ours(answered))) {
            Ok(Ok(Verdict::Compared(agreement))) if agreement.matches() => {
                self.counters.matched.bump();
            }
            Ok(Ok(Verdict::Compared(_))) => self.counters.mismatched.bump(),
            Ok(Ok(Verdict::GameNotFinite)) => self.counters.game_not_finite.bump(),
            Ok(Ok(Verdict::SolvedWhereGameFailed)) => {
                self.counters.solved_where_game_failed.bump();
            }
            Ok(Err(refusal)) => self.count(refusal),
            Err(_) => self.turn_off(),
        }
        answered
    }

    // Whether the game's solver answers the call alone: our path is off, or the player has the speed-ups off.
    fn stood_down(&self) -> bool {
        self.off.load(Ordering::Relaxed) || self.paused.load(Ordering::Relaxed)
    }

    fn pass_to_game(&self, game: impl FnOnce() -> bool) -> bool {
        let answered = game();
        if answered {
            self.counters.game_true_after.bump();
        } else {
            self.counters.game_false_after.bump();
        }
        answered
    }

    fn count(&self, refusal: Refusal) {
        match refusal {
            Refusal::OverLimit => self.counters.over_limit.bump(),
            Refusal::Layout(error) => self.counters.layout(error).bump(),
            Refusal::BadDependency => self.counters.bad_dependency.bump(),
            Refusal::Solve(error) => self.counters.solve_failed.of(error).bump(),
            Refusal::Unavailable => self.counters.unavailable.bump(),
        }
    }

    fn turn_off(&self) {
        self.off.store(true, Ordering::Relaxed);
        self.counters.panicked.bump();
    }
}

// The arguments of one call that our code reads.
struct Call {
    solver: *const DantzigSolver,
    a: *const MatrixX,
    b: *const VectorX,
    x: *mut VectorX,
    lo: *const VectorX,
    hi: *const VectorX,
    dependency: *const AlignedArray<i32>,
}

impl Call {
    // Borrowing the call mutably prevents a second read, and with it a second slice over x, while the first lives.
    //
    // # Safety
    // The pointers are the ones the game passed to solveMLCP, read during that call, and nothing else touches the
    // arrays while the returned slices live.
    unsafe fn read(&mut self) -> Result<SolveArgs<'_>, LayoutError> {
        // SAFETY: the caller's contract.
        unsafe {
            bullet::read_args(
                self.solver,
                self.a,
                self.b,
                self.x,
                self.lo,
                self.hi,
                self.dependency,
            )
        }
    }

    // A's storage, to be overwritten whole; borrowed the same way as `read`.
    //
    // # Safety
    // As for `read`.
    unsafe fn a_mut(&mut self) -> Result<&mut [f32], LayoutError> {
        // SAFETY: the caller's contract.
        unsafe { bullet::matrix_storage_mut(self.a) }
    }
}

// Writes our answer into the game's x; a refusal leaves it untouched.
//
// # Safety
// As for `Call::read`.
unsafe fn solve_in_place(cpu: Avx2Fma, call: &mut Call) -> Result<(), Refusal> {
    // SAFETY: the caller's contract.
    let args = unsafe { call.read() }.map_err(Refusal::Layout)?;
    if !bullet::accepts_start(args.x, args.acceptable_limit) {
        return Err(Refusal::OverLimit);
    }
    with_work(cpu, |work| {
        let problem = Problem::new(args.b, args.lo, args.hi, args.dependency)?;
        let mut matrix = dense(cpu, &args)?;
        work.solver
            .solve(&mut matrix, &problem, args.x)
            .map_err(Refusal::Solve)
    })
    .unwrap_or(Err(Refusal::Unavailable))
}

// Solves into the thread's own buffer after the game's solver answered the call (`answered`) or failed. When it
// answered, x holds its answer and ours is measured against it (`Agreement` assumes finite answers, so a non-finite one
// is counted separately); when it failed, x still holds the start, which is checked against its limit first.
//
// # Safety
// As for `Call::read`.
unsafe fn check_beside_game(
    cpu: Avx2Fma,
    call: &mut Call,
    answered: bool,
) -> Result<Verdict, Refusal> {
    // SAFETY: the caller's contract.
    let args = unsafe { call.read() }.map_err(Refusal::Layout)?;
    if answered && !args.x.iter().all(|value| value.is_finite()) {
        return Ok(Verdict::GameNotFinite);
    }
    if !answered && !bullet::accepts_start(args.x, args.acceptable_limit) {
        return Err(Refusal::OverLimit);
    }
    with_work(cpu, |work| {
        let problem = Problem::new(args.b, args.lo, args.hi, args.dependency)?;
        let mut matrix = dense(cpu, &args)?;
        work.ours.resize(args.b.len(), 0.0);
        work.solver
            .solve(&mut matrix, &problem, &mut work.ours)
            .map_err(Refusal::Solve)?;
        if !answered {
            return Ok(Verdict::SolvedWhereGameFailed);
        }
        let (lo, hi) = work.solver.stage2_bounds();
        Ok(Verdict::Compared(Agreement::measure(
            args.b, &work.ours, args.x, lo, hi,
        )))
    })
    .unwrap_or(Err(Refusal::Unavailable))
}

fn dense<'a>(cpu: Avx2Fma, args: &SolveArgs<'a>) -> Result<Dense<'a>, Refusal> {
    // read_args has already checked that A holds n x n floats.
    Dense::new(cpu, args.b.len(), args.a).map_err(|_| Refusal::Layout(LayoutError::StorageSize))
}

// Runs `f` with this thread's solver, created on the thread's first call. `None` when the solver is in use (a call
// re-entered the hook) or already gone (the thread is exiting).
fn with_work<R>(cpu: Avx2Fma, f: impl FnOnce(&mut Work) -> R) -> Option<R> {
    WORK.try_with(|cell| {
        let mut work = cell.try_borrow_mut().ok()?;
        Some(f(work.get_or_insert_with(|| Work {
            solver: Solver::new(cpu),
            ours: Vec::new(),
            jscratch: JScratch::default(),
            blocks: Vec::new(),
            parts: Parts::default(),
            body: BodySolver::new(cpu),
            body_x: Vec::new(),
        })))
    })
    .ok()
    .flatten()
}

// A call's problem on the A defined by its J-form and CFM, as the J-form path's levers take it.
#[derive(Clone, Copy)]
struct JProblem<'a> {
    form: &'a JForm<'a>,
    cfm: f32,
    problem: &'a Problem<'a>,
}

// Whether two answers are the same floats bit for bit; zero and negative zero differ.
fn bit_equal(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

#[cfg(test)]
mod test_contacts;
#[cfg(test)]
mod tests;
