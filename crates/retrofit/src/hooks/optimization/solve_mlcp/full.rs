//! Full mode's part of the detour: calls whose A the formation left unformed.
//!
//! The J-form read at the formation site answers the call once it is checked against it: the call's solver must be
//! the object's own, and the J-form's A must have the call's size and, bit for bit, the diagonal the game formed. With
//! the body lever on, the call is solved in body space; a call that gets no answer there goes on to the dense path,
//! where with the split on a call whose blocks fall into independent parts is answered part by part, and any other is
//! solved whole. If a J-form solve fails, A is rebuilt exactly as the game would have formed it and the game's solver
//! answers.
//!
//! A call nothing can answer returns false, and skipping stops for the rest of the session: an unformed A can go
//! nowhere else, the game's solver must never see one, and later formations are better left to the game.

use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};

use retrofit_mlcp::{Avx2Fma, Block, JMatrix, Matrix, Problem, ProblemError, SolveError};

use super::body::BodyLever;
use super::split::SplitLever;
use super::{Call, Dispatch, JProblem, Refusal, Work, with_work};
use crate::game::bullet::mlcp_solver;
use crate::game::bullet::{self, MatrixX};
use crate::hooks::optimization::jform_locate;
use crate::hooks::optimization::unformed::{Pending, Table};
use crate::stats::FullCounters;

/// How a call on an unformed A ended in our code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum UnformedEnd {
    /// Our solver answered from the J-form, into the game's x.
    Answered,
    /// A was rebuilt the way the game forms it, for the game's solver.
    Rebuilt(RebuildReason),
    /// The call starts past the game's limit: false, which is the game's solver's own answer to it.
    OverLimit,
    Unanswered(Unanswered),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RebuildReason {
    Solve(SolveError),
    BadDependency,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unanswered {
    Layout,
    /// The J-form read at the formation site could not be read again.
    Relocate,
    /// The J-form disagrees with the call: a different solver object, size or diagonal.
    Check,
    Rebuild,
    Unavailable,
}

/// The J-form path's levers: the body path first, then the split on the dense path behind it.
#[derive(Clone, Copy)]
pub(super) struct Levers<'a> {
    pub body: BodyLever<'a>,
    pub split: SplitLever<'a>,
}

// Full mode's dispatch: the safe path for a formed A, its own path for an unformed one. Counters, table and switches
// are passed in so tests can use their own.
pub(super) struct FullDispatch<'a, const N: usize> {
    pub dispatch: Dispatch<'a>,
    pub counters: &'a FullCounters,
    pub table: &'a Table<N>,
    pub skipping_off: &'a AtomicBool,
}

impl<const N: usize> FullDispatch<'_, N> {
    /// What the formation of `a` used, if it was skipped. The record is removed: only one call takes it.
    pub fn take(&self, a: *const MatrixX) -> Option<Pending> {
        self.table.take(a as usize)
    }

    /// A formed A: the safe path. A panic there turns our solver off, and skipping with it, before the game's solver
    /// takes the call, since an unformed A needs our solver. A formation another thread skipped before that still
    /// reaches `unformed`, which returns false for it.
    pub fn formed(
        &self,
        ours: impl FnOnce() -> Result<(), Refusal>,
        game: impl FnOnce() -> bool,
    ) -> bool {
        self.dispatch.answer(ours, || {
            if self.dispatch.off.load(Ordering::Relaxed) {
                self.skipping_off.store(true, Ordering::Relaxed);
            }
            game()
        })
    }

    /// An unformed A: `ours` answers it or rebuilds it, and `game` answers a rebuilt one.
    pub fn unformed(
        &self,
        ours: impl FnOnce() -> UnformedEnd,
        game: impl FnOnce() -> bool,
    ) -> bool {
        if self.dispatch.off.load(Ordering::Relaxed) {
            self.skipping_off.store(true, Ordering::Relaxed);
            self.counters.off.bump();
            return false;
        }
        // Unwind safety: our code writes A only as the rebuild's last step, and the game's x only as a solve's last
        // step, except in either lever's check mode, where the parts or the body path are solved after the dense path
        // has written x. A panic returns false for the call, so the game reads neither, and turns our solver and
        // skipping off before this thread returns.
        match panic::catch_unwind(AssertUnwindSafe(ours)) {
            Ok(UnformedEnd::Answered) => {
                self.counters.j_answered.bump();
                true
            }
            Ok(UnformedEnd::Rebuilt(reason)) => {
                match reason {
                    RebuildReason::Solve(error) => self.counters.j_failed.of(error).bump(),
                    RebuildReason::BadDependency => self.counters.j_bad_dependency.bump(),
                }
                let answered = game();
                if answered {
                    self.counters.rebuilt_true.bump();
                } else {
                    self.counters.rebuilt_false.bump();
                }
                answered
            }
            Ok(UnformedEnd::OverLimit) => {
                self.counters.over_limit.bump();
                false
            }
            Ok(UnformedEnd::Unanswered(reason)) => {
                let counter = match reason {
                    Unanswered::Layout => &self.counters.layout,
                    Unanswered::Relocate => &self.counters.relocate_failed,
                    Unanswered::Check => &self.counters.check_failed,
                    Unanswered::Rebuild => &self.counters.rebuild_failed,
                    Unanswered::Unavailable => &self.counters.unavailable,
                };
                counter.bump();
                self.skipping_off.store(true, Ordering::Relaxed);
                false
            }
            Err(_) => {
                self.dispatch.off.store(true, Ordering::Relaxed);
                self.skipping_off.store(true, Ordering::Relaxed);
                self.counters.panicked.bump();
                false
            }
        }
    }
}

/// Our handling of an A whose formation was skipped with `pending`.
///
/// # Safety
/// As for `Call::read`; the call's A is the m_A of a btMLCPSolver past its skipped formation, and nothing writes that
/// solver's J-form during the call.
pub(super) unsafe fn solve_unformed(
    cpu: Avx2Fma,
    call: &mut Call,
    pending: Pending,
    levers: Levers<'_>,
) -> UnformedEnd {
    // SAFETY: the caller's contract.
    with_work(cpu, |work| unsafe {
        answer_unformed(work, call, pending, levers)
    })
    .unwrap_or(UnformedEnd::Unanswered(Unanswered::Unavailable))
}

// # Safety
// As for `solve_unformed`.
unsafe fn answer_unformed(
    work: &mut Work,
    call: &mut Call,
    pending: Pending,
    levers: Levers<'_>,
) -> UnformedEnd {
    let (object, dantzig) = (mlcp_solver::solver_of(call.a), call.solver);
    // SAFETY: the caller's contract.
    let Ok(args) = (unsafe { call.read() }) else {
        return UnformedEnd::Unanswered(Unanswered::Layout);
    };
    if !bullet::accepts_start(args.x, args.acceptable_limit) {
        return UnformedEnd::OverLimit;
    }
    // SAFETY: the caller's contract: a live btMLCPSolver past its formation, its J-form unchanged.
    let Ok(form) =
        (unsafe { jform_locate::locate(object, pending.contact_rows, &mut work.blocks) })
    else {
        return UnformedEnd::Unanswered(Unanswered::Relocate);
    };
    // SAFETY: as above.
    if unsafe { mlcp_solver::dantzig_of(object) }.cast_const() != dantzig {
        return UnformedEnd::Unanswered(Unanswered::Check);
    }
    // The diagonal check comes before anything is done with the J-form, the rebuild included: a J-form that does not
    // belong to this call must not overwrite its A either.
    let reason = {
        let mut matrix = work.jscratch.matrix(form, pending.cfm);
        if !agrees_on_diagonal_blocks(&matrix, form.blocks(), args.a, args.b.len()) {
            return UnformedEnd::Unanswered(Unanswered::Check);
        }
        match Problem::new(args.b, args.lo, args.hi, args.dependency) {
            Err(ProblemError::BadDependency { .. }) => RebuildReason::BadDependency,
            // read_args has already checked that every vector has A's row count.
            Err(ProblemError::LengthMismatch { .. }) => {
                return UnformedEnd::Unanswered(Unanswered::Layout);
            }
            Ok(problem) => {
                let call = JProblem {
                    form: &form,
                    cfm: pending.cfm,
                    problem: &problem,
                };
                let (solver, parts) = (&mut work.solver, &mut work.parts);
                let dense = |x: &mut [f32]| levers.split.solve(solver, parts, call, &mut matrix, x);
                match levers
                    .body
                    .solve(&mut work.body, &mut work.body_x, call, args.x, dense)
                {
                    Ok(()) => return UnformedEnd::Answered,
                    Err(error) => RebuildReason::Solve(error),
                }
            }
        }
    };
    // The call's view of A and x ends here; A is overwritten whole.
    // SAFETY: the caller's contract.
    let Ok(a) = (unsafe { call.a_mut() }) else {
        return UnformedEnd::Unanswered(Unanswered::Rebuild);
    };
    match work.jscratch.rebuild_dense(&form, pending.cfm, a) {
        Ok(()) => UnformedEnd::Rebuilt(reason),
        Err(_) => UnformedEnd::Unanswered(Unanswered::Rebuild),
    }
}

// Whether `matrix` is n x n and matches the game's `a` (n x n, row-major) bit for bit on the lower triangle of every
// diagonal block, the diagonal included. The game forms those blocks and adds the CFM even when the rest of the
// formation was skipped, and the blocks cover every row.
fn agrees_on_diagonal_blocks(
    matrix: &JMatrix<'_, '_>,
    blocks: &[Block],
    a: &[f32],
    n: usize,
) -> bool {
    matrix.n() == n
        && blocks.iter().all(|block| {
            let start = block.row as usize;
            (start..start + block.rows as usize).all(|i| {
                (start..=i).all(|j| {
                    a.get(i * n + j)
                        .is_some_and(|element| element.to_bits() == matrix.element(i, j).to_bits())
                })
            })
        })
}

#[cfg(test)]
mod tests;
