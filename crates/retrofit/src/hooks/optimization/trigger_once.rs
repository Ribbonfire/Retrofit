//! Skips one of the two contact computations the game makes every tick for a big creation in water, and both of them
//! while the creation is certain to touch the water.
//!
//! The physics step computes the contacts of every pair in the world, triggers included. Once the bodies have moved,
//! the game's trigger scan computes them again over each trigger's own pair list, with separate algorithms and points.
//! The physics step of the next tick then starts from the same positions.
//!
//! No code reads the points from the physics step. The trigger scan reads its own, the solver leaves out every pair
//! with a no-response body, the island manager neither joins nor wakes anything through one, and the sweeps of
//! characters and other ghosts read only the pairs those ghosts are in. This was read in 1.1.0.917, in every function
//! that takes a manifold's bodies and points. A test build that skipped the step's calls and watched the skipped
//! algorithm agreed: nothing asked for its points, and a ship of 17 000 parts came to rest in the same place.
//!
//! The lever replaces slot 1 of the compound algorithm's vtable. It skips a call that pairs a creation of at least
//! `MIN_PARTS` parts with the water when the water's own list holds that creation under another algorithm. For a
//! smaller creation the lookup is not worth its cost. The dispatcher stores a pair's algorithm before calling it, so a
//! call from the water's own list always finds itself there. A skipped algorithm may still hold child algorithms from
//! an earlier state of the creation. The lever marks it outdated, and the game drops them if it runs that algorithm
//! again.
//!
//! The water's own call is skipped too while one part shows that the creation still touches; see `touch`.
//!
//! In check mode the game makes every call. Slot 3, which returns an algorithm's points, is replaced as well and counts
//! requests for a pair whose last call would have been skipped. The solver and the island manager bypass that slot and
//! read the dispatcher's list of all points; that they ignore these pairs is known from their code only. After each of
//! the water's own calls that would have been skipped, the creation has to touch.
//!
//! Nothing here logs: each call bumps counters in `stats`, and the log writer thread reports them.

use std::collections::HashSet;
use std::ffi::c_void;
use std::mem;
use std::sync::{Mutex, OnceLock, PoisonError};

use crate::config::LeverMode;
use crate::game::build::TriggerOnceSites;
use crate::game::bullet::compound::{CompoundAlgorithm, CompoundShape, ManifoldsFn, ProcessFn};
use crate::game::bullet::contact::{self, ObjectWrapper};
use crate::game::bullet::{ghost, islands};
use crate::game::buoyancy::FindWaterFn;
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::slot;
use crate::speed_up;
use crate::stats::{self, TriggerOnceCounters};

#[cfg(test)]
mod tests;
mod touch;

use touch::{Anchors, Pair};

/// Creations with fewer parts go to the game without a lookup in the water's list.
const MIN_PARTS: i32 = 64;

/// Never a shape's real revision: the game counts them up from 1.
const OUTDATED: i32 = -1;

/// One processCollision call's arguments.
#[derive(Clone, Copy)]
pub(super) struct Call {
    pub algorithm: *mut CompoundAlgorithm,
    pub wrappers: [*const ObjectWrapper; 2],
    pub info: *const c_void,
    pub result: *mut c_void,
}

/// Which of the two computations a call belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whose {
    /// The physics step's, for a creation that is also in the water's own list.
    Steps,
    /// The one from the water's own list.
    Waters,
    /// Any other pair.
    Neither,
}

/// The algorithms whose last call would have been skipped. Used in check mode only.
#[derive(Default)]
pub(super) struct Watch(Mutex<Option<HashSet<usize>>>);

impl Watch {
    const fn new() -> Self {
        Self(Mutex::new(None))
    }

    // The address of a freed algorithm can be reused for another pair, so every call updates its entry.
    fn note(&self, algorithm: *mut CompoundAlgorithm, left_out: bool) {
        let mut noted = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let noted = noted.get_or_insert_default();
        if left_out {
            noted.insert(algorithm as usize);
        } else {
            noted.remove(&(algorithm as usize));
        }
    }

    /// Whether the requested points are ones that on mode would not have computed. Nothing is noted while the lever is
    /// off, so the old notes are dropped then.
    fn misses(&self, mode: LeverMode, algorithm: *mut CompoundAlgorithm) -> bool {
        let mut noted = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if mode == LeverMode::Off {
            *noted = None;
        }
        noted
            .as_ref()
            .is_some_and(|noted| noted.contains(&(algorithm as usize)))
    }
}

/// The lever as one call sees it, with everything it uses passed in so tests can use their own.
pub(super) struct Lever<'a> {
    pub process: ProcessFn,
    pub manifolds: ManifoldsFn,
    pub water_vtable: usize,
    pub mode: LeverMode,
    pub counters: &'a TriggerOnceCounters,
    pub watch: &'a Watch,
    game: &'a touch::Game,
    anchors: &'a Anchors,
}

impl Lever<'_> {
    /// Handles one processCollision call.
    ///
    /// # Safety
    /// These are the game's arguments for the compound algorithm's processCollision, on its calling thread: a live
    /// compound algorithm and live wrappers of live objects. Each object's user pointer is its own proxy or null.
    pub unsafe fn run(&self, call: Call) {
        let whose = match self.mode {
            LeverMode::Off => Whose::Neither,
            // SAFETY: the caller's contract.
            LeverMode::On | LeverMode::Check => unsafe { self.whose(&call) },
        };
        if self.mode == LeverMode::Check {
            self.watch.note(call.algorithm, whose == Whose::Steps);
        }
        match whose {
            Whose::Steps => {
                self.counters.left_out.bump();
                if self.mode == LeverMode::On {
                    // SAFETY: the caller's contract: the algorithm is live, and only this thread uses it during the
                    // call.
                    unsafe { (*call.algorithm).revision = OUTDATED };
                    return;
                }
            }
            // SAFETY: the caller's contract; `whose` has established that the pair is a creation and the water.
            Whose::Waters => return unsafe { self.own(call) },
            Whose::Neither => {}
        }
        // SAFETY: the caller's contract.
        unsafe { self.by_game(call) };
    }

    // Handles a call from the water's own list.
    //
    // # Safety
    // As for `run`, for a call that is `Whose::Waters`.
    unsafe fn own(&self, call: Call) {
        // SAFETY: the caller's contract, for every call here. The pair is not used after this call returns.
        let (pair, name) = unsafe {
            let [creation, water] = in_order(&call).map(|wrapper| &*wrapper);
            let name = (call.algorithm.cast_const(), contact::shape(creation).cast());
            (Pair::of(self.game, call.algorithm, creation, water), name)
        };
        let anchor = self.anchors.of(name);
        let holds = match (&pair, anchor) {
            (Some(pair), Some(anchor)) if self.mode == LeverMode::On => pair.holds(anchor),
            (Some(pair), Some(anchor)) => pair.would_hold(anchor),
            _ => false,
        };
        if holds {
            self.counters.touching.bump();
            if self.mode == LeverMode::On {
                return;
            }
        } else {
            self.counters.own.bump();
        }
        // SAFETY: as above.
        unsafe { self.by_game(call) };
        if !holds {
            let anchor = pair.as_ref().and_then(Pair::deepest);
            self.anchors.set(name, anchor);
            return;
        }
        // SAFETY: as above, and `manifolds` belongs to the compound algorithm's class.
        let touches = pair.is_some_and(|pair| unsafe { pair.touches(self.manifolds) });
        if !touches {
            self.counters.lost.bump();
        }
    }

    // # Safety
    // As for `run`.
    unsafe fn by_game(&self, call: Call) {
        let [wrapper0, wrapper1] = call.wrappers;
        // SAFETY: the caller's contract.
        unsafe { (self.process)(call.algorithm, wrapper0, wrapper1, call.info, call.result) };
    }

    // # Safety
    // As for `run`.
    unsafe fn whose(&self, call: &Call) -> Whose {
        // SAFETY: the caller's contract.
        unsafe {
            let [creation, water] = in_order(call);
            let shape = contact::shape(creation).cast::<CompoundShape>();
            let (parts, _) = islands::array_parts(&raw const (*shape).children);
            // A compound nested in a creation has its own algorithm, which is in no list.
            if parts < MIN_PARTS
                || contact::has_parent(creation)
                || contact::no_response(creation)
                || !contact::no_response(water)
                || !contact::proxy_has_vtable(water, self.water_vtable)
            {
                return Whose::Neither;
            }
            // A proxy of the water's class belongs to a pair-caching ghost. Its list changes only while the world
            // searches for pairs, which is over before any algorithm is called.
            let ghost = contact::object(water).cast();
            match ghost::own_algorithm(ghost, contact::object(creation)) {
                Some(own) if own == call.algorithm.cast() => Whose::Waters,
                Some(_) => Whose::Steps,
                None => Whose::Neither,
            }
        }
    }
}

// Returns the compound's wrapper first.
//
// # Safety
// The call's algorithm is live.
unsafe fn in_order(call: &Call) -> [*const ObjectWrapper; 2] {
    let [wrapper0, wrapper1] = call.wrappers;
    // SAFETY: the caller's contract; the algorithm's flag tells which wrapper is the compound's.
    if unsafe { (*call.algorithm).swapped } {
        [wrapper1, wrapper0]
    } else {
        [wrapper0, wrapper1]
    }
}

struct Hook {
    process: ProcessFn,
    manifolds: ManifoldsFn,
    water_vtable: usize,
    game: touch::Game,
    mode: LeverMode,
}

// Set once, before any slot is replaced.
static HOOK: OnceLock<Hook> = OnceLock::new();
static WATCH: Watch = Watch::new();
static ANCHORS: Anchors = Anchors::new();

/// Points the compound algorithm's processCollision slot at the lever, which `_pinned` keeps loaded for good. In check
/// mode its getAllContactManifolds slot is replaced first. `mode` is on or check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`.
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &TriggerOnceSites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let process = address(sites.process.rva)?;
    let process_slot = address(sites.process_slot_rva)?;
    let manifolds = address(sites.manifolds.rva)?;
    let manifolds_slot = address(sites.manifolds_slot_rva)?;
    let triggers = sites.triggers_read.qword_read_target();
    let triggers = address(triggers.ok_or(InstallError::OutsideImage)?)?;
    let find_water = address(sites.find_water_rva)?;
    // SAFETY: each address is the game function discovery found by its reference body, with the type named.
    let hook = unsafe {
        Hook {
            process: mem::transmute::<usize, ProcessFn>(process),
            manifolds: mem::transmute::<usize, ManifoldsFn>(manifolds),
            water_vtable: address(sites.water_trigger_vtable_rva)?,
            game: touch::Game {
                find_water: mem::transmute::<usize, FindWaterFn>(find_water),
                triggers: triggers as *const usize,
                convex_vtable: address(sites.convex_vtable_rva)?,
            },
            mode,
        }
    };
    HOOK.set(hook).map_err(|_| InstallError::AlreadyInstalled)?;
    if mode == LeverMode::Check {
        let detour: ManifoldsFn = manifolds_detour;
        // SAFETY: the vtable slot discovery found holding the function, in the exe's image, which stays mapped. The
        // detour has its signature and calls it, so a call through the slot is well-formed at any moment.
        unsafe { slot::swap(manifolds_slot as *mut usize, manifolds, detour as usize) }
            .map_err(InstallError::at("getAllContactManifolds' slot"))?;
    }
    let detour: ProcessFn = process_detour;
    // SAFETY: as above, for processCollision.
    unsafe { slot::swap(process_slot as *mut usize, process, detour as usize) }
        .map_err(InstallError::at("the compound's processCollision slot"))
}

fn hook() -> &'static Hook {
    // Without the game's functions no creation would collide with anything.
    HOOK.get().unwrap_or_else(|| std::process::abort())
}

// # Safety
// Called through the compound algorithm's vtable with processCollision's arguments.
unsafe extern "C-unwind" fn process_detour(
    algorithm: *mut CompoundAlgorithm,
    wrapper0: *const ObjectWrapper,
    wrapper1: *const ObjectWrapper,
    info: *const c_void,
    result: *mut c_void,
) {
    let hook = hook();
    let lever = Lever {
        process: hook.process,
        manifolds: hook.manifolds,
        water_vtable: hook.water_vtable,
        mode: speed_up::lever(hook.mode),
        counters: &stats::TRIGGER_ONCE,
        watch: &WATCH,
        game: &hook.game,
        anchors: &ANCHORS,
    };
    let call = Call {
        algorithm,
        wrappers: [wrapper0, wrapper1],
        info,
        result,
    };
    // SAFETY: the game's own arguments.
    unsafe { lever.run(call) }
}

// # Safety
// Called through the compound algorithm's vtable with getAllContactManifolds' arguments.
unsafe extern "C-unwind" fn manifolds_detour(
    algorithm: *mut CompoundAlgorithm,
    manifolds: *mut c_void,
) {
    let hook = hook();
    if WATCH.misses(speed_up::lever(hook.mode), algorithm) {
        stats::TRIGGER_ONCE.asked.bump();
    }
    // SAFETY: the game's own arguments.
    unsafe { (hook.manifolds)(algorithm, manifolds) }
}
