//! Skips createMLCPFast's formation of A (Bullet's "Compute A", the loop over each body's constraints) wherever the
//! J-form behind A can answer the solveMLCP call that follows.
//!
//! The site right after m_A's resize jumps to a thunk that calls `decide`. A skipped formation leaves A's off-diagonal
//! blocks unformed and is recorded in `unformed::UNFORMED` with what the call needs to see A through its J-form. The
//! game still forms the diagonal blocks and adds the CFM, so A's diagonal is the game's either way, and the call
//! checks the J-form against it.
//!
//! The game forms A itself wherever the J-form cannot stand in for it:
//! - skipping is off (`SKIPPING_OFF`), or the player has the speed-ups off (`speed_up`);
//! - the call would not reach the detour (`CallTarget`);
//! - split impulse is on: solveMLCP copies A before its first call and solves the copy in a second one;
//! - the J-form cannot be read (including a formation with no rows, where solveMLCP returns before any call);
//! - every slot of the table is in use.

use std::cell::RefCell;
use std::ops::Range;
use std::panic::{self, AssertUnwindSafe};
use std::ptr;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use retrofit_mlcp::Block;

use super::jform_locate;
use super::unformed::{self, Pending, Table};
use crate::game::build::FullModeSites;
use crate::game::bullet;
use crate::game::bullet::mlcp_solver::{self, ContactSolverInfo, MlcpSolver};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::code;
use crate::patch::stub::{self, JumpedFrom};
use crate::speed_up;
use crate::stats::{self, FullCounters};

mod thunk;

/// Set when skipping stops for the rest of the session: a call on an unformed A that nothing could answer
/// (`full::Unanswered`), or our code switched off after a panic or by the kill switch. Every later formation is the
/// game's own.
pub static SKIPPING_OFF: AtomicBool = AtomicBool::new(false);

static CALL_TARGET: OnceLock<CallTarget> = OnceLock::new();

/// Where the solveMLCP call after a skipped formation must arrive: a solver object of the class whose vtable discovery
/// found, with that vtable's solveMLCP slot still holding the detour. A solver of another class, or a slot another mod
/// hooked after Retrofit, would get an unformed A it cannot see through.
#[derive(Clone, Copy, Debug)]
pub struct CallTarget {
    pub vtable: usize,
    /// The address of the vtable's solveMLCP slot.
    pub slot: usize,
    pub detour: usize,
}

impl CallTarget {
    // # Safety
    // `solver` is a live btMLCPSolver whose m_solver is null or a live solver object, and `self.slot` lies in the
    // loaded exe's image.
    unsafe fn reached_from(&self, solver: *const MlcpSolver) -> bool {
        // SAFETY: the caller's contract.
        let dantzig = unsafe { mlcp_solver::dantzig_of(solver) };
        // SAFETY: as above. The slot is one aligned word in the exe's image, which stays mapped; a hook replacing it
        // writes the whole word.
        !dantzig.is_null()
            && unsafe { bullet::vtable_of(dantzig) } == self.vtable
            && unsafe { ptr::read_volatile(self.slot as *const usize) } == self.detour
    }
}

thread_local! {
    // The blocks each physics thread reads J-forms into, reused across formations.
    static BLOCKS: RefCell<Vec<Block>> = const { RefCell::new(Vec::new()) };
}

/// The function the thunk calls; returning true skips the formation.
type DecideFn = unsafe extern "C" fn(*const MlcpSolver, *const ContactSolverInfo, u32) -> bool;

/// Redirects createMLCPFast's formation site to a thunk that calls `decide`, and returns the thunk's code range for the
/// fault watch. A formation is skipped only for a call that reaches `target`. `_pinned` keeps `decide` loaded for good.
/// A thunk published for a site that then refuses the jump stays unused: published code is never freed.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`; `target` names the verified btDantzigSolver vtable, its
/// solveMLCP slot in `image` and the detour installed there; no other thread runs createMLCPFast while the site is
/// written (`code::write_jump`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &FullModeSites,
    target: CallTarget,
) -> Result<Range<usize>, InstallError> {
    CALL_TARGET
        .set(target)
        .map_err(|_| InstallError::AlreadyInstalled)?;
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let decide: DecideFn = decide;
    let targets = thunk::Targets {
        decide: decide as usize,
        resume: address(sites.formation_resume.rva)?,
        skip_to: address(sites.formation_skip_to.rva)?,
    };
    // SAFETY: the caller's contract.
    unsafe { patch_site(sites, address(sites.formation.rva)?, targets) }
}

// # Safety
// `site` holds the formation bytes of `sites` in a loaded image's code, inside a function framed the way
// createMLCPFast is at that site (the registers and frame slots `thunk` reads), and `targets` are that function's
// resume and skip-to addresses and a decision with DecideFn's signature. No other thread runs the site while it is
// written.
unsafe fn patch_site(
    sites: &FullModeSites,
    site: usize,
    targets: thunk::Targets,
) -> Result<Range<usize>, InstallError> {
    let thunk = thunk::assemble(sites, targets);
    // SAFETY: the caller's contract: the site's image stays loaded, and the jump arrives with the site's stack, which
    // the thunk's frames describe.
    let stub = unsafe { stub::publish(&thunk.code, &thunk.frames, JumpedFrom::Body(site)) }
        .map_err(InstallError::at("the formation thunk"))?;
    // SAFETY: the caller's contract; the thunk expects exactly the site's registers and stack.
    unsafe { code::write_jump(site as *mut u8, &sites.formation.bytes, stub) }
        .map_err(InstallError::at("the formation site"))?;
    Ok(stub..stub + thunk.code.len())
}

// # Safety
// The thunk passes the game's own solver object at its formation site, its infoGlobal and its numContactRows.
unsafe extern "C" fn decide(
    solver: *const MlcpSolver,
    info: *const ContactSolverInfo,
    contact_rows: u32,
) -> bool {
    let decider = Decider {
        counters: &stats::FULL,
        table: &unformed::UNFORMED,
        off: &SKIPPING_OFF,
        paused: &speed_up::PAUSED,
        // Set by `install` before the site is patched.
        target: CALL_TARGET.get(),
    };
    // SAFETY: the caller's contract.
    unsafe { decider.decide(solver, info, contact_rows) }
}

// The decision, with its counters, table, switches and call target passed in so tests can use their own.
struct Decider<'a, const N: usize> {
    counters: &'a FullCounters,
    table: &'a Table<N>,
    off: &'a AtomicBool,
    paused: &'a AtomicBool,
    target: Option<&'a CallTarget>,
}

impl<const N: usize> Decider<'_, N> {
    // Whether to skip the formation of `solver`'s A; a skipped A is recorded. A panic means A is formed and skipping
    // is turned off.
    //
    // # Safety
    // `solver` is a btMLCPSolver at its formation site, its m_solver null or a live solver object, `info` is null or
    // its infoGlobal, nothing writes the solver's J-form while this runs, and the target's slot lies in the loaded
    // exe's image.
    unsafe fn decide(
        &self,
        solver: *const MlcpSolver,
        info: *const ContactSolverInfo,
        contact_rows: u32,
    ) -> bool {
        // Unwind safety: a panic leaves at most a half-filled block buffer, which the next read clears first, and
        // skipping is turned off before the thread returns to the game.
        let decided = panic::catch_unwind(AssertUnwindSafe(|| {
            let a = mlcp_solver::a_of(solver) as usize;
            // A record left by a formation whose call never came would make this A's next call treat it as unformed,
            // whether it is or not.
            if self.table.take(a).is_some() {
                self.counters.stale.bump();
            }
            BLOCKS
                .try_with(|blocks| {
                    let mut blocks = blocks.try_borrow_mut().ok()?;
                    // SAFETY: the caller's contract.
                    Some(unsafe { self.decide_with(a, solver, info, contact_rows, &mut blocks) })
                })
                .ok()
                .flatten()
        }));
        match decided {
            Ok(Some(skip)) => skip,
            Ok(None) => {
                self.counters.formed_unavailable.bump();
                false
            }
            Err(_) => {
                self.off.store(true, Ordering::Relaxed);
                self.counters.decide_panicked.bump();
                false
            }
        }
    }

    // # Safety
    // As for `decide`; `a` is the solver's m_A.
    unsafe fn decide_with(
        &self,
        a: usize,
        solver: *const MlcpSolver,
        info: *const ContactSolverInfo,
        contact_rows: u32,
        blocks: &mut Vec<Block>,
    ) -> bool {
        if self.off.load(Ordering::Relaxed) || self.paused.load(Ordering::Relaxed) {
            self.counters.formed_off.bump();
            return false;
        }
        let reaches_ours = |target: &CallTarget| {
            // SAFETY: the caller's contract.
            unsafe { target.reached_from(solver) }
        };
        if !self.target.is_some_and(reaches_ours) {
            self.counters.formed_not_ours.bump();
            return false;
        }
        // SAFETY: the caller's contract.
        let Some(settings) = (unsafe { mlcp_solver::read_settings(info) }) else {
            self.counters.formed_no_settings.bump();
            return false;
        };
        if settings.split_impulse {
            self.counters.formed_split_impulse.bump();
            return false;
        }
        // SAFETY: the caller's contract.
        if let Err(error) = unsafe { jform_locate::locate(solver, contact_rows, blocks) } {
            self.counters.located(error);
            return false;
        }
        let pending = Pending {
            cfm: settings.cfm,
            contact_rows,
        };
        match self.table.record(a, pending) {
            Ok(()) => {
                self.counters.skipped.bump();
                true
            }
            Err(unformed::Full) => {
                self.counters.formed_table_full.bump();
                false
            }
        }
    }
}

#[cfg(test)]
mod tests;
