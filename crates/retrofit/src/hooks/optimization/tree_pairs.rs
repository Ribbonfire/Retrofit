//! A faster tree-pair traversal for the narrowphase: the walk over two compounds' AABB trees that finds their
//! overlapping children for compound-against-compound collision.
//!
//! The traversal's only call is retargeted to the detour, which collects the leaf pairs with our own walk
//! (`traverse`) and then calls the game's leaf callback for each, in the game's order. Measured: +4.9 % tick rate on
//! moving player builds.
//!
//! Collecting first and calling afterwards relies on one fact: nothing in a call writes the trees, the transform or the
//! threshold, the leaf callback included. Check mode confirmed it in game on large player builds: 7.18 M calls gave
//! the same leaf calls as the game's, half of them collected before any of the game's leaf calls ran.
//!
//! The game's traversal handles the whole call when an internal node has a null first child (the game's loop would
//! read through it), and for the rest of the session once the detour has stopped after a panic. The detour collects
//! before it calls any leaf callback, so a call it gives up on has had nothing done to it. In check mode the game's
//! traversal runs on every call with its leaf call retargeted to a recorder, the detour collects alongside it first,
//! and the two lists are compared (`check`); the game's calls are the ones that count.
//!
//! Nothing here logs: each call bumps counters in `stats`, and the log writer thread reports them.

use std::cell::Cell;
use std::ffi::c_void;
use std::mem;
use std::panic::{self, AssertUnwindSafe};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::LeverMode;
use crate::game::build::TreePairSites;
use crate::game::bullet::dbvt::{DbvtNode, LeafFn, Transform, TraverseFn};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::call;
use crate::speed_up;
use crate::stats::{self, TreePairCounters};

mod check;
mod traverse;

use traverse::{Entry, LeafPair, NullChild};

/// The game's traversal and leaf callback, at the addresses discovery found.
#[derive(Clone, Copy)]
pub struct Game {
    pub traverse: TraverseFn,
    pub leaf: LeafFn,
}

/// The lever as one call sees it: the game's functions, the mode, and the counters and switch it uses, passed in so
/// tests can use their own.
pub(super) struct Lever<'a> {
    pub game: &'a Game,
    pub mode: LeverMode,
    pub counters: &'a TreePairCounters,
    pub stopped: &'a AtomicBool,
}

struct Hook {
    game: Game,
    mode: LeverMode,
}

// Set once, before any call is retargeted.
static HOOK: OnceLock<Hook> = OnceLock::new();
// Set by a panic in the detour.
static STOPPED: AtomicBool = AtomicBool::new(false);

/// The detour's working buffers, kept per thread. They grow to the largest call the thread has seen, after which a
/// call allocates nothing. A call nested in a leaf callback finds them taken and works in fresh ones.
#[derive(Default)]
pub(super) struct Scratch {
    stack: Vec<Entry>,
    pairs: Vec<LeafPair>,
    /// Check mode only: the game's leaf calls.
    record: Vec<LeafPair>,
}

thread_local! {
    static SCRATCH: Cell<Scratch> = const {
        Cell::new(Scratch {
            stack: Vec::new(),
            pairs: Vec::new(),
            record: Vec::new(),
        })
    };
}

/// One call's arguments, as the game passes them to its traversal.
#[derive(Clone, Copy)]
pub(super) struct Call {
    pub roots: [*const DbvtNode; 2],
    pub transform: *const Transform,
    pub state: *mut c_void,
    pub threshold: f32,
}

impl Call {
    /// # Safety
    /// The game's arguments for its traversal, on its calling thread.
    pub unsafe fn by_game(&self, game: &Game) {
        let [root0, root1] = self.roots;
        // SAFETY: the caller's contract.
        unsafe {
            (game.traverse)(root0, root1, self.transform, self.state, self.threshold);
        }
    }
}

/// How the detour's collection ended on one call.
pub(super) enum Collected {
    Pairs,
    NullChild,
    Panicked,
}

/// Retargets the traversal's call to the detour, which `_pinned` keeps loaded for good. `mode` is on or check. In
/// check mode the traversal's leaf call is retargeted to the recorder first, so the detour never runs without it.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs either call yet
/// (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &TreePairSites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let traversal = address(sites.traversal.rva)?;
    let leaf = address(sites.leaf.rva)?;
    let call_site = address(sites.call_site.rva)?;
    let leaf_site = address(sites.leaf_site.rva)?;
    // SAFETY: each address is the game function discovery found by its reference body, with the type named.
    let game = unsafe {
        Game {
            traverse: mem::transmute::<usize, TraverseFn>(traversal),
            leaf: mem::transmute::<usize, LeafFn>(leaf),
        }
    };
    HOOK.set(Hook { game, mode })
        .map_err(|_| InstallError::AlreadyInstalled)?;
    if mode == LeverMode::Check {
        let recorder: LeafFn = record_leaf;
        // SAFETY: the verified leaf call in the exe's code, which stays loaded; no thread runs it yet (the caller's
        // contract); the recorder takes the leaf callback's arguments and calls it.
        unsafe { call::retarget(leaf_site as *mut u8, leaf, recorder as usize) }
            .map_err(InstallError::at("the traversal's leaf call"))?;
    }
    let detour: TraverseFn = traverse_detour;
    // SAFETY: as above, for the traversal's call; the detour takes the traversal's arguments and does its work.
    unsafe { call::retarget(call_site as *mut u8, traversal, detour as usize) }.map_err(
        InstallError::at(match mode {
            LeverMode::Check => {
                "the leaf call's recorder stays and only passes calls on: the traversal's call"
            }
            _ => "the traversal's call",
        }),
    )
}

fn hook() -> &'static Hook {
    // A call reaches the detour or the recorder only after HOOK is set. Without the game's functions the compounds
    // would collide with nothing.
    HOOK.get().unwrap_or_else(|| std::process::abort())
}

// # Safety
// Called from the traversal's call site, with the traversal's arguments.
unsafe extern "C-unwind" fn traverse_detour(
    root0: *const DbvtNode,
    root1: *const DbvtNode,
    transform: *const Transform,
    state: *mut c_void,
    threshold: f32,
) {
    let hook = hook();
    let lever = Lever {
        game: &hook.game,
        mode: speed_up::lever(hook.mode),
        counters: &stats::TREE_PAIRS,
        stopped: &STOPPED,
    };
    let call = Call {
        roots: [root0, root1],
        transform,
        state,
        threshold,
    };
    // SAFETY: the game's own arguments.
    unsafe { lever.run(call) };
}

// # Safety
// Called from the traversal's leaf call site in check mode, with the leaf callback's arguments.
unsafe extern "C-unwind" fn record_leaf(
    state: *mut c_void,
    a: *const DbvtNode,
    b: *const DbvtNode,
) {
    check::note(a, b);
    // SAFETY: the game's leaf callback on its own arguments.
    unsafe { (hook().game.leaf)(state, a, b) };
}

impl Lever<'_> {
    /// One call of the traversal.
    ///
    /// # Safety
    /// The game's arguments for its traversal, on its calling thread. In check mode the game's traversal has its leaf
    /// call retargeted to the recorder (`check::note`).
    pub unsafe fn run(&self, call: Call) {
        if self.mode == LeverMode::Off {
            // Startup retargets nothing when the lever is off; an installed detour is switched off here at runtime by
            // the speed-up switch or the kill switch.
            // SAFETY: the caller's contract.
            unsafe { call.by_game(self.game) };
            return;
        }
        if self.stopped.load(Ordering::Relaxed) {
            self.counters.after_stop.bump();
            // SAFETY: the caller's contract.
            unsafe { self.by_game(&call) };
            return;
        }
        let mut scratch = SCRATCH.take();
        // SAFETY: the caller's contract.
        unsafe {
            if self.mode == LeverMode::Check {
                check::run(self, &call, &mut scratch);
            } else {
                self.replace(&call, &mut scratch);
            }
        }
        SCRATCH.set(scratch);
    }

    // The detour collects; the pairs go to the game's leaf callback, or the whole call goes to the game's traversal.
    //
    // # Safety
    // As for `run`.
    unsafe fn replace(&self, call: &Call, scratch: &mut Scratch) {
        // SAFETY: the caller's contract.
        match unsafe { self.collect(call, scratch) } {
            Collected::Pairs => {
                self.counters.traversed.bump();
                self.counters.leaf_calls.add(scratch.pairs.len() as u64);
                for &(a, b) in &scratch.pairs {
                    // SAFETY: the game's leaf callback on its own state and two leaves of its trees, in its order.
                    unsafe { (self.game.leaf)(call.state, a, b) };
                }
            }
            // SAFETY: the caller's contract; the detour called no leaf callback.
            Collected::NullChild | Collected::Panicked => unsafe { self.by_game(call) },
        }
    }

    /// Runs our walk on `call` into `scratch.pairs`, counting the case where it gives up; a panic stops the detour.
    ///
    /// # Safety
    /// As for `run`.
    pub unsafe fn collect(&self, call: &Call, scratch: &mut Scratch) -> Collected {
        let Scratch { stack, pairs, .. } = scratch;
        // Unwind safety: a panic leaves only the scratch buffers half written, and every call clears them first.
        let collected = panic::catch_unwind(AssertUnwindSafe(|| {
            #[cfg(test)]
            tests::panic_if_asked();
            // SAFETY: the game's trees, transform and threshold, which nothing writes during the call.
            unsafe { traverse::collect(call.roots, call.transform, call.threshold, stack, pairs) }
        }));
        match collected {
            Ok(Ok(())) => Collected::Pairs,
            Ok(Err(NullChild)) => {
                self.counters.null_child.bump();
                Collected::NullChild
            }
            Err(_) => {
                self.counters.panicked.bump();
                self.stopped.store(true, Ordering::Relaxed);
                Collected::Panicked
            }
        }
    }

    // The game's whole traversal; in check mode, kept apart from any outer call's record.
    //
    // # Safety
    // As for `run`.
    unsafe fn by_game(&self, call: &Call) {
        // SAFETY: the caller's contract.
        unsafe {
            if self.mode == LeverMode::Check {
                check::by_game_unrecorded(call, self.game);
            } else {
                call.by_game(self.game);
            }
        }
    }
}

#[cfg(test)]
mod test_trees;
#[cfg(test)]
mod tests;
