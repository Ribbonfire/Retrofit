//! A two-phase replacement for the island manager's addManifoldsToIslands.
//!
//! The island manager's addManifoldsToIslands slot points at the detour, which files the dispatcher's manifolds into
//! the active islands in two phases (`replace`). The game's loop does the same work in one pass: for each manifold,
//! wake the partner of an awake kinematic body, then append the manifold to its island. Phase 1 reads everything the
//! loop's decisions depend on that the loop itself cannot change; phase 2 repeats the decisions in the loop's order
//! through the game's own activate, getIsland and allocator, so every island array, wake and lookup-memo write is the
//! one the game's loop makes. Measured on large player builds: 3.64 ms a tick for the game's call, 1.55 ms in two
//! phases.
//!
//! The game's function handles the whole call when the dispatcher's slots are not the ParallelDispatcher functions
//! discovery found (the getters the detour reads manifolds through, and getManifoldByIndexInternal, which the game's
//! loop reads them through); when a manifold or a body is null (the game's loop reads through a null manifold, and
//! through a null body next to an awake one); and for the rest of the session once the detour has stopped, after a
//! panic or after an allocation returned null where the game's own push_back would have written through it. In check
//! mode the detour files alongside the game (`check`) and the game's filing is kept.
//!
//! Nothing here logs: each call bumps counters in `stats`, and the log writer thread reports them.

use std::cell::{Cell, RefCell};
use std::mem;
use std::panic::{self, AssertUnwindSafe};
use std::slice;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::LeverMode;
use crate::game::build::ManifoldSites;
use crate::game::bullet::islands::{
    self, ActivateFn, AddManifoldsFn, AlignedAllocFn, AlignedFreeFn, Allocator, Dispatcher,
    GetIslandFn, IslandManager, MANIFOLD_BY_INDEX_SLOT, MANIFOLD_POINTER_SLOT, ManifoldByIndexFn,
    ManifoldPointerFn, NEEDS_RESPONSE_SLOT, NUM_MANIFOLDS_SLOT, NeedsResponseFn, NumManifoldsFn,
    PersistentManifold,
};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::slot;
use crate::speed_up;
use crate::stats::{self, ManifoldCounters};

mod check;
mod replace;

use replace::Entry;

/// The game's functions the detour calls or expects, at the addresses discovery found.
#[derive(Clone, Copy)]
pub struct Game {
    pub add_manifolds: AddManifoldsFn,
    pub get_island: GetIslandFn,
    pub activate: ActivateFn,
    pub allocator: Allocator,
    pub needs_response: NeedsResponseFn,
    pub num_manifolds: NumManifoldsFn,
    /// Never called by the detour, but a dispatcher must hold it in its slot because the game's loop reads through it.
    pub manifold_by_index: ManifoldByIndexFn,
    pub manifold_pointer: ManifoldPointerFn,
}

/// The lever as one call sees it: the game's functions, the mode, and the counters and switch it uses, passed in so
/// tests can use their own.
pub(super) struct Lever<'a> {
    pub game: &'a Game,
    pub mode: LeverMode,
    pub counters: &'a ManifoldCounters,
    pub stopped: &'a AtomicBool,
}

struct Hook {
    game: Game,
    mode: LeverMode,
}

// Set once, before the slot points at the detour.
static HOOK: OnceLock<Hook> = OnceLock::new();
// Set by a panic or a failed allocation in the detour.
static STOPPED: AtomicBool = AtomicBool::new(false);

thread_local! {
    // Phase 1's entries, one per manifold. The buffer grows to the largest call the thread has seen; after that a call
    // allocates nothing.
    static ENTRIES: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
}

/// Points the island manager's addManifoldsToIslands slot (`slot_rva`) at the detour, which `_pinned` keeps loaded
/// for good. `mode` is on or check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites` and the island manager's vtable holding `slot_rva`.
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &ManifoldSites,
    slot_rva: u32,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let original = address(sites.add_manifolds.rva)?;
    let slot = address(slot_rva)?;
    // SAFETY: each address is the game function discovery found by its reference body, with the type named.
    let game = unsafe {
        Game {
            add_manifolds: mem::transmute::<usize, AddManifoldsFn>(original),
            get_island: mem::transmute::<usize, GetIslandFn>(address(sites.get_island.rva)?),
            activate: mem::transmute::<usize, ActivateFn>(address(sites.activate.rva)?),
            allocator: Allocator {
                alloc: mem::transmute::<usize, AlignedAllocFn>(address(sites.aligned_alloc.rva)?),
                free: mem::transmute::<usize, AlignedFreeFn>(address(sites.aligned_free.rva)?),
            },
            needs_response: mem::transmute::<usize, NeedsResponseFn>(address(
                sites.needs_response.rva,
            )?),
            num_manifolds: mem::transmute::<usize, NumManifoldsFn>(address(
                sites.num_manifolds.rva,
            )?),
            manifold_by_index: mem::transmute::<usize, ManifoldByIndexFn>(address(
                sites.manifold_by_index.rva,
            )?),
            manifold_pointer: mem::transmute::<usize, ManifoldPointerFn>(address(
                sites.manifold_pointer.rva,
            )?),
        }
    };
    HOOK.set(Hook { game, mode })
        .map_err(|_| InstallError::AlreadyInstalled)?;
    let detour: AddManifoldsFn = add_manifolds_detour;
    // SAFETY: a vtable slot in the exe's .rdata, which stays mapped, holding the game's addManifoldsToIslands; the
    // detour has its signature.
    unsafe { slot::swap(slot as *mut usize, original, detour as usize) }
        .map_err(InstallError::at("the island manager's slot"))
}

// # Safety
// Called through the island manager's vtable slot, the way buildAndProcessIslands calls addManifoldsToIslands.
unsafe extern "C" fn add_manifolds_detour(
    manager: *mut IslandManager,
    dispatcher: *mut Dispatcher,
) {
    let Some(hook) = HOOK.get() else {
        // The slot points here only once HOOK is set. Without the game's function the islands would get no manifolds
        // and bodies would fall through each other.
        std::process::abort();
    };
    let lever = Lever {
        game: &hook.game,
        mode: speed_up::lever(hook.mode),
        counters: &stats::MANIFOLDS,
        stopped: &STOPPED,
    };
    // SAFETY: the game's own arguments.
    unsafe { lever.run(manager, dispatcher) };
}

/// The dispatcher's manifolds, read through its own getters once its slots are confirmed to be the verified ones.
#[derive(Clone, Copy)]
pub(super) struct Manifolds {
    pub dispatcher: *mut Dispatcher,
    pub array: *const *mut PersistentManifold,
    pub count: usize,
}

impl Manifolds {
    /// # Safety
    /// As for `Lever::run`; the slice is valid for the rest of the call.
    pub unsafe fn as_slice<'a>(&self) -> &'a [*mut PersistentManifold] {
        if self.count == 0 {
            &[]
        } else {
            // SAFETY: the dispatcher's own array of `count` manifolds, which nothing in the call changes.
            unsafe { slice::from_raw_parts(self.array, self.count) }
        }
    }
}

impl Lever<'_> {
    /// One call of addManifoldsToIslands.
    ///
    /// # Safety
    /// The game's arguments: its island manager, with the active islands buildAndProcessIslands set up, and its
    /// dispatcher.
    pub unsafe fn run(&self, manager: *mut IslandManager, dispatcher: *mut Dispatcher) {
        // SAFETY: the game's own function on its own arguments, wherever it is called below.
        let game = || unsafe { (self.game.add_manifolds)(manager, dispatcher) };
        if self.mode == LeverMode::Off {
            // Startup installs no hook when the lever is off; an installed one is switched off here at runtime by
            // the speed-up switch or the kill switch.
            return game();
        }
        if self.stopped.load(Ordering::Relaxed) {
            self.counters.after_stop.bump();
            return game();
        }
        // SAFETY: the caller's contract.
        let Some(manifolds) = (unsafe { self.manifolds(dispatcher) }) else {
            self.counters.foreign_dispatcher.bump();
            return game();
        };
        // Taken out for the call and put back afterwards, so no borrow is held across the game's functions.
        let mut entries = ENTRIES.take();
        // SAFETY: the caller's contract; the dispatcher's slots are the verified ones.
        unsafe { self.file(manager, manifolds, &mut entries) };
        ENTRIES.set(entries);
    }

    // # Safety
    // As for `run`.
    unsafe fn file(
        &self,
        manager: *mut IslandManager,
        manifolds: Manifolds,
        entries: &mut Vec<Entry>,
    ) {
        // SAFETY: the game's own function on its own arguments.
        let game = || unsafe { (self.game.add_manifolds)(manager, manifolds.dispatcher) };
        // Whether the detour has written to the game's islands or bodies; after that, the game's function can no
        // longer take over the call.
        let touched = Cell::new(false);
        // Unwind safety: phase 1 writes only `entries`, and a panic after `touched` is set stops the detour for the
        // session.
        let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
            if self.mode == LeverMode::Check {
                // SAFETY: the caller's contract.
                unsafe { check::run(self, manager, manifolds, entries, &touched) }
            } else {
                // SAFETY: as above.
                unsafe { self.replace(manager, manifolds, entries, &touched) }
            }
        }));
        match outcome {
            Ok(Filing::Filed { lost }) => {
                self.counters.filed.bump();
                if lost > 0 {
                    self.counters.alloc_failed.add(lost);
                    self.stopped.store(true, Ordering::Relaxed);
                }
            }
            Ok(Filing::NullPointer) => {
                self.counters.null_body.bump();
                game();
            }
            Err(_) => {
                self.counters.panicked.bump();
                self.stopped.store(true, Ordering::Relaxed);
                if !touched.get() {
                    game();
                }
            }
        }
    }

    // # Safety
    // As for `run`.
    unsafe fn replace(
        &self,
        manager: *mut IslandManager,
        manifolds: Manifolds,
        entries: &mut Vec<Entry>,
        touched: &Cell<bool>,
    ) -> Filing {
        // SAFETY: the caller's contract.
        let slice = unsafe { manifolds.as_slice() };
        // SAFETY: as above.
        if !unsafe {
            replace::classify(
                slice,
                manifolds.dispatcher,
                self.game.needs_response,
                entries,
            )
        } {
            return Filing::NullPointer;
        }
        touched.set(true);
        // SAFETY: phase 1's entries for these manifolds, none with a null body.
        let lost = unsafe { replace::apply(manager, slice, entries, self.game) };
        Filing::Filed { lost }
    }

    // The dispatcher's manifolds, if its slots hold the functions discovery found: the ones the detour calls, and the
    // one the game's loop reads each manifold through, so both read the same manifolds.
    //
    // # Safety
    // `dispatcher` is a live btDispatcher.
    unsafe fn manifolds(&self, dispatcher: *mut Dispatcher) -> Option<Manifolds> {
        let game = self.game;
        let expected = [
            (NEEDS_RESPONSE_SLOT, game.needs_response as usize),
            (NUM_MANIFOLDS_SLOT, game.num_manifolds as usize),
            (MANIFOLD_BY_INDEX_SLOT, game.manifold_by_index as usize),
            (MANIFOLD_POINTER_SLOT, game.manifold_pointer as usize),
        ];
        let holds = |(slot, function): (u32, usize)| {
            // SAFETY: a live dispatcher's vtable, which has these slots (btDispatcher's own).
            unsafe { islands::dispatcher_slot(dispatcher, slot) == function }
        };
        if !expected.into_iter().all(holds) {
            return None;
        }
        // SAFETY: the verified getters on the dispatcher they belong to.
        let (count, array) = unsafe {
            (
                (game.num_manifolds)(dispatcher),
                (game.manifold_pointer)(dispatcher),
            )
        };
        let count = usize::try_from(count).unwrap_or(0);
        (count == 0 || !array.is_null()).then_some(Manifolds {
            dispatcher,
            array: array.cast_const(),
            count,
        })
    }
}

/// How the detour ended a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Filing {
    /// Filed; `lost` manifolds were left out of their islands by a failed allocation.
    Filed { lost: u64 },
    /// A null manifold or body: the game's function handled the call untouched.
    NullPointer,
}

#[cfg(test)]
mod tests;
