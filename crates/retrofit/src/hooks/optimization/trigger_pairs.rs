//! Skips the narrowphase of a creation's part against the water while the part already has a contact point.
//!
//! The water's trigger stays active, so for each creation in it the compound algorithm runs Bullet's convex-convex
//! GJK/EPA for every part against the trigger every tick, asleep or not. Once the trigger-contact lever skips the
//! material lookup, this is all of the water's remaining cost. The game's buoyancy reads which bodies the trigger
//! holds and their shapes' transforms, not the points. What fills the trigger's contents was not found in the code;
//! the working assumption, borne out by measurement, is that a body is held while its pair keeps a point.
//!
//! The compound algorithm refreshes its parts' manifolds before walking the parts, which drops any point whose bodies
//! moved apart beyond the breaking threshold. While a part's own manifold still holds a point after that, the lever
//! answers the part's convex-convex call by returning at once (`keeps_point`); once the refresh empties the manifold
//! the call runs, and a part that still touches gets its point back in the same tick. So after each tick a part has a
//! point whenever it has one in the game's own run, up to the breaking threshold. The kept point is the one first
//! found and then refreshed, not GJK's newest, and near an edge it can be dropped a tick before the game's fresher one
//! would be. The points of a no-response pair reach no solver. Measured with an earlier version that kept the point of
//! any no-response pair: the water held the same bodies as without it, at rest and with the creations moving, at
//! 1.64x and 1.43x the tick rate; land was unchanged.
//!
//! The call it answers skips what processCollision does besides finding points: its own refresh at the end, whose
//! contact-processed callbacks do nothing for an area trigger's points (the callback skips physics type 11) and which
//! ages the points; the contact-added callback for a point it replaces (with `trigger_contacts=on` that callback skips
//! a no-response point anyway); and setting the result's manifold, which nothing reads after a compound's part call.
//!
//! Only the water qualifies: the no-response side's physics proxy must have WaterAreaTriggerProxy's vtable. A character
//! is a no-response object too, and its depenetration sweep reads the points of these very manifolds; other area
//! triggers were never measured. And only an algorithm made by a compound: its part's wrapper has the compound's as its
//! parent and fills a manifold of its own. A triangle mesh's algorithms have a parent too, but share the mesh's
//! manifold, which is refreshed after the triangles rather than before; a body the dispatcher pairs directly has no
//! parent, and nothing refreshes its manifold before the call. Everything else goes to the game. The water as a
//! compound's part, against a creation's part, is included: in stock Bullet the compound-compound algorithm also
//! refreshes its pairs' manifolds before its tree walk, though that algorithm was not checked in this exe.
//!
//! Discovery pins every offset and type number the lever reads, but two premises come from reading the game's code and
//! are not checked at each start: that the compound algorithms refresh before they walk (check mode's emptied count
//! would expose a build where they no longer do), and that the callback found by its body is the one the game installs.
//!
//! The lever sits in slot 1 of the convex-convex vtable, which every convex-convex call goes through; a call it does
//! not keep goes to the game's processCollision. Check mode runs the game's function for every call and counts the
//! calls it would have kept where the game's call left the manifold with no point. That tests the refresh the skip
//! relies on, since a point the refresh kept can only be dropped by a call with no refresh before it. It cannot see the
//! effect of on mode's older points. The detour is "C-unwind": processCollision is the game's C++, and an exception it
//! throws passes through to the game's own handler.
//!
//! Nothing here logs. Call counters are kept per thread and added to the shared ones every `FLUSH_EVERY` calls, so the
//! hot path writes no shared cache line; check mode, being a diagnostic, bumps shared counters for each call it would
//! keep.

use std::cell::Cell;
use std::ffi::c_void;
use std::mem;
use std::sync::OnceLock;

use crate::config::LeverMode;
use crate::game::build::TriggerPairSites;
use crate::game::bullet::contact::{self, ObjectWrapper};
use crate::game::bullet::convex::{self, ConvexAlgorithm, ProcessFn};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::slot;
use crate::speed_up;
use crate::stats::{self, TriggerPairCounters};

#[cfg(test)]
mod tests;

const FLUSH_EVERY: u32 = 4096;

struct Hook {
    process: ProcessFn,
    water_vtable: usize,
    mode: LeverMode,
}

static HOOK: OnceLock<Hook> = OnceLock::new();

/// One processCollision call's arguments.
#[derive(Clone, Copy)]
pub(super) struct Pair {
    pub algorithm: *mut ConvexAlgorithm,
    pub wrappers: [*const ObjectWrapper; 2],
    pub info: *const c_void,
    pub result: *mut c_void,
}

impl Pair {
    /// # Safety
    /// The game's arguments for processCollision, on its calling thread.
    unsafe fn by_game(&self, process: ProcessFn) {
        let [wrapper0, wrapper1] = self.wrappers;
        // SAFETY: the caller's contract.
        unsafe { process(self.algorithm, wrapper0, wrapper1, self.info, self.result) }
    }
}

/// Calls counted on this thread and not yet added to the shared counters.
#[derive(Clone, Copy, Default)]
pub(super) struct Tally {
    kept: u32,
    to_game: u32,
}

thread_local! {
    static TALLY: Cell<Tally> = const { Cell::new(Tally { kept: 0, to_game: 0 }) };
}

/// The lever as one call sees it, with its game function, the water's vtable, mode and counters passed in so tests can
/// use their own.
pub(super) struct Lever<'a> {
    pub process: ProcessFn,
    pub water_vtable: usize,
    pub mode: LeverMode,
    pub counters: &'a TriggerPairCounters,
    pub flush_every: u32,
}

impl Lever<'_> {
    /// `run` with this thread's tally.
    ///
    /// # Safety
    /// As for `run`.
    pub unsafe fn run_on_thread(&self, call: Pair) {
        let mut tally = TALLY.get();
        // SAFETY: the caller's contract.
        unsafe { self.run(call, &mut tally) };
        TALLY.set(tally);
    }

    /// One processCollision call.
    ///
    /// # Safety
    /// The game's arguments for processCollision, on its calling thread: live wrappers of live objects, each with its
    /// own proxy or none as its user pointer, and a live convex-convex algorithm.
    pub unsafe fn run(&self, call: Pair, tally: &mut Tally) {
        // Off (the speed-up switch or the kill switch) goes straight to the game without reading anything first.
        // SAFETY: the caller's contract.
        let keeps = self.mode != LeverMode::Off && unsafe { self.keeps_point(&call) };
        match self.mode {
            LeverMode::On if keeps => {
                tally.kept += 1;
                self.flush_if_due(tally);
            }
            LeverMode::Check if keeps => {
                // SAFETY: the caller's contract.
                unsafe { call.by_game(self.process) };
                self.counters.checked.bump();
                // SAFETY: the live algorithm the game's call has just filled; its own manifold is still its own.
                if unsafe { convex::own_points(call.algorithm) } == 0 {
                    self.counters.emptied.bump();
                }
            }
            // Off: startup installs nothing for it, so the speed-up switch or the kill switch turned it off and every
            // call goes to the game.
            LeverMode::On | LeverMode::Check | LeverMode::Off => {
                tally.to_game += 1;
                self.flush_if_due(tally);
                // SAFETY: the caller's contract.
                unsafe { call.by_game(self.process) };
            }
        }
    }

    /// Whether the call is a compound's part against the water whose own manifold, refreshed by the compound this
    /// tick, still holds a point.
    ///
    /// # Safety
    /// As for `run`.
    unsafe fn keeps_point(&self, pair: &Pair) -> bool {
        let [wrapper0, wrapper1] = pair.wrappers;
        // SAFETY: the caller's contract.
        let (part, water) = match unsafe {
            (
                contact::no_response(wrapper0),
                contact::no_response(wrapper1),
            )
        } {
            (true, false) => (wrapper1, wrapper0),
            (false, true) => (wrapper0, wrapper1),
            _ => return false,
        };
        // SAFETY: as above. The proxy is read last: a point left after the compound's refresh means the game's
        // contact-processed callback read both objects' user pointers and called slot 0 of a non-null one this tick.
        unsafe {
            contact::has_parent(part)
                && convex::own_points(pair.algorithm) > 0
                && contact::proxy_has_vtable(water, self.water_vtable)
        }
    }

    fn flush_if_due(&self, tally: &mut Tally) {
        if tally.kept + tally.to_game >= self.flush_every {
            self.counters.kept.add(u64::from(tally.kept));
            self.counters.to_game.add(u64::from(tally.to_game));
            *tally = Tally::default();
        }
    }
}

/// Points processCollision's slot at the lever, which `_pinned` keeps loaded for good. `mode` is on or check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`.
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &TriggerPairSites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let process = address(sites.process.rva)?;
    let slot = address(sites.process_slot_rva)?;
    let water_vtable = address(sites.water_trigger_vtable_rva)?;
    // SAFETY: the game function discovery found by its reference body, with the type named.
    let process_fn = unsafe { mem::transmute::<usize, ProcessFn>(process) };
    HOOK.set(Hook {
        process: process_fn,
        water_vtable,
        mode,
    })
    .map_err(|_| InstallError::AlreadyInstalled)?;
    let detour: ProcessFn = process_collision;
    // SAFETY: the vtable slot discovery found holding processCollision, in the exe's image, which stays mapped. The
    // detour has its signature and calls it, so a call through the slot is well-formed on any thread at any moment.
    unsafe { slot::swap(slot as *mut usize, process, detour as usize) }
        .map_err(InstallError::at("processCollision's slot"))
}

fn hook() -> &'static Hook {
    // The detour runs only after HOOK is set, since the slot is swapped after it. Without the game's function there
    // is nothing to pass a call on to.
    HOOK.get().unwrap_or_else(|| std::process::abort())
}

// # Safety
// Called through the convex-convex vtable with processCollision's arguments. The game sets a collision object's user
// pointer to its physics proxy or null, and the contact-processed callback reads it at the same offset for every
// point.
unsafe extern "C-unwind" fn process_collision(
    algorithm: *mut ConvexAlgorithm,
    wrapper0: *const ObjectWrapper,
    wrapper1: *const ObjectWrapper,
    info: *const c_void,
    result: *mut c_void,
) {
    let hook = hook();
    let lever = Lever {
        process: hook.process,
        water_vtable: hook.water_vtable,
        mode: speed_up::lever(hook.mode),
        counters: &stats::TRIGGER_PAIRS,
        flush_every: FLUSH_EVERY,
    };
    let call = Pair {
        algorithm,
        wrappers: [wrapper0, wrapper1],
        info,
        result,
    };
    // SAFETY: the game's own arguments.
    unsafe { lever.run_on_thread(call) }
}
