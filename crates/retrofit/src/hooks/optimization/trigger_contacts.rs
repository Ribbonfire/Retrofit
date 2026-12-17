//! Skips Bullet's contact-added callback for the contact points of a no-response pair: a body against a water or area
//! trigger.
//!
//! The game's callback is its material lookup. It writes a new point's combined friction and restitution, finding the
//! touched child of a creation with a sphere query over its child tree. Only the constraint solver reads those two
//! values, and a no-response pair never reaches it. A trigger stays active, so its pairs with every part inside it get
//! new points every tick, sleeping bodies included. Measured on large player builds in water: the lookup took 5.8 ms
//! of the physics worker's 22.8 ms per tick, and skipping it for those points gave 1.70x the tick rate in water with
//! land unchanged, the bodies staying tick by tick within the game's own run-to-run spread.
//!
//! The game stores its lookup in the global at every physics init and reads it only in addContactPoint
//! (`build::TriggerContactSites`). The init's only call is retargeted to `init_detour`, which runs the init and then
//! points the global at `contact_added` while it still holds the game's lookup. `contact_added` returns at once for a
//! point of a no-response pair and passes every other point to the game's lookup; in check mode it passes them all,
//! and for a no-response point compares the point before and after the game's call. Both detours are "C-unwind": the
//! init and the lookup are the game's C++, and an exception either throws passes through to the game's own handler.
//!
//! Nothing here logs. In on mode the point counters are kept per thread and added to the shared ones every
//! `FLUSH_EVERY` points, so the hot path (a million points a second in water) writes no shared cache line; the shared
//! counts lag by fewer than `FLUSH_EVERY` points per thread. Check mode, being a diagnostic, bumps shared counters for
//! every no-response point.

use std::cell::Cell;
use std::ffi::c_void;
use std::mem;
use std::sync::OnceLock;

use crate::config::LeverMode;
use crate::game::build::TriggerContactSites;
use crate::game::bullet::contact::{self, ContactAddedFn, ObjectWrapper, POINT_SIZE};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::call;
use crate::patch::slot::{self, SwapError};
use crate::speed_up;
use crate::stats::{self, TriggerContactCounters};

#[cfg(test)]
mod tests;

/// PhysicsBase's init: the physics object and the one argument its caller passes.
type InitFn = unsafe extern "C-unwind" fn(physics: *mut c_void, argument: *mut c_void);

const FLUSH_EVERY: u32 = 4096;

struct Hook {
    init: InitFn,
    lookup: ContactAddedFn,
    /// The address of the global `gContactAddedCallback`.
    global: usize,
    mode: LeverMode,
}

static HOOK: OnceLock<Hook> = OnceLock::new();

/// One contact-added call's arguments, as addContactPoint passes them.
#[derive(Clone, Copy)]
pub(super) struct Contact {
    pub point: *mut u8,
    pub wrappers: [*const ObjectWrapper; 2],
    pub parts: [i32; 2],
    pub indices: [i32; 2],
}

impl Contact {
    /// # Safety
    /// The game's arguments for the callback, on its calling thread.
    unsafe fn by_game(&self, lookup: ContactAddedFn) -> bool {
        let [wrapper0, wrapper1] = self.wrappers;
        // SAFETY: the caller's contract.
        unsafe {
            lookup(
                self.point,
                wrapper0,
                self.parts[0],
                self.indices[0],
                wrapper1,
                self.parts[1],
                self.indices[1],
            )
        }
    }
}

/// Points counted on this thread and not yet added to the shared counters.
#[derive(Clone, Copy, Default)]
pub(super) struct Tally {
    skipped: u32,
    to_game: u32,
}

thread_local! {
    static TALLY: Cell<Tally> = const { Cell::new(Tally { skipped: 0, to_game: 0 }) };
}

/// The lever as one call sees it, with its game function, mode and counters passed in so tests can use their own.
pub(super) struct Lever<'a> {
    pub lookup: ContactAddedFn,
    pub mode: LeverMode,
    pub counters: &'a TriggerContactCounters,
    pub flush_every: u32,
}

impl Lever<'_> {
    /// `run` with this thread's tally.
    ///
    /// # Safety
    /// As for `run`.
    pub unsafe fn run_on_thread(&self, call: Contact) -> bool {
        let mut tally = TALLY.get();
        // SAFETY: the caller's contract.
        let answer = unsafe { self.run(call, &mut tally) };
        TALLY.set(tally);
        answer
    }

    /// Handles one new contact point; the return value is discarded by addContactPoint.
    ///
    /// # Safety
    /// The game's arguments for the callback, on its calling thread.
    pub unsafe fn run(&self, call: Contact, tally: &mut Tally) -> bool {
        let [wrapper0, wrapper1] = call.wrappers;
        // Off: startup installs nothing for it, so the speed-up switch or the kill switch turned it off; every point
        // goes to the game without reading the wrappers first.
        let to_game = self.mode == LeverMode::Off
            // SAFETY: the callback's wrappers, live for the call (the caller's contract).
            || !unsafe { contact::either_no_response(wrapper0, wrapper1) };
        if to_game {
            tally.to_game += 1;
            self.flush_if_due(tally);
            // SAFETY: the caller's contract.
            return unsafe { call.by_game(self.lookup) };
        }
        if self.mode == LeverMode::On {
            tally.skipped += 1;
            self.flush_if_due(tally);
            return false;
        }
        // SAFETY: the stored point addContactPoint passes, POINT_SIZE bytes inside its manifold.
        let before = unsafe { call.point.cast::<[u8; POINT_SIZE]>().read_unaligned() };
        // SAFETY: the caller's contract.
        let answer = unsafe { call.by_game(self.lookup) };
        // SAFETY: as above.
        let after = unsafe { call.point.cast::<[u8; POINT_SIZE]>().read_unaligned() };
        self.counters.checked.bump();
        if contact::differs_beyond_material(&before, &after) {
            self.counters.changed_beyond.bump();
        }
        answer
    }

    fn flush_if_due(&self, tally: &mut Tally) {
        if tally.skipped + tally.to_game >= self.flush_every {
            self.counters.skipped.add(u64::from(tally.skipped));
            self.counters.to_game.add(u64::from(tally.to_game));
            *tally = Tally::default();
        }
    }
}

/// The callback global and the two values it may hold for the lever: the game's lookup and the lever itself.
#[derive(Clone, Copy)]
struct Global {
    pub slot: *mut usize,
    pub lookup: usize,
    pub lever: usize,
}

/// Runs the game's physics init, then takes over the global the init has just stored the lookup in.
///
/// # Safety
/// The init's arguments, with `global.slot` the callback global, mapped for good.
unsafe fn init_then_take_over(
    init: InitFn,
    physics: *mut c_void,
    argument: *mut c_void,
    global: Global,
    counters: &TriggerContactCounters,
) {
    // SAFETY: the caller's contract.
    unsafe {
        init(physics, argument);
        take_over(global, counters);
    }
}

/// Points the global at the lever if it holds the game's lookup.
///
/// # Safety
/// `global.slot` is the callback global, mapped for good.
unsafe fn take_over(global: Global, counters: &TriggerContactCounters) {
    // SAFETY: the caller's contract; the lever takes the lookup's arguments in the same convention.
    match unsafe { slot::swap(global.slot, global.lookup, global.lever) } {
        Ok(()) => counters.took_over.bump(),
        // Two physics inits overlapped on two threads: both stored the lookup, and the other one swapped first.
        Err(SwapError::Foreign(held)) if held == global.lever => {}
        Err(SwapError::Foreign(_)) => counters.foreign.bump(),
        Err(SwapError::Misaligned | SwapError::Protect(_)) => counters.unwritable.bump(),
    }
}

/// Retargets the physics init's call to the detour, which `_pinned` keeps loaded for good. `mode` is on or check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs the init's call yet
/// (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &TriggerContactSites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let init = address(sites.init.rva)?;
    let init_call = address(sites.init_call.rva)?;
    let lookup = address(sites.callback.rva)?;
    let global = address(sites.store.qword_store_target().ok_or(InstallError::Shape(
        "the callback's store is not a qword store",
    ))?)?;
    if global % mem::align_of::<usize>() != 0 {
        return Err(InstallError::Shape(
            "the callback's global is not pointer-aligned",
        ));
    }
    // SAFETY: each address is the game function discovery found by its reference body, with the type named.
    let (init_fn, lookup_fn) = unsafe {
        (
            mem::transmute::<usize, InitFn>(init),
            mem::transmute::<usize, ContactAddedFn>(lookup),
        )
    };
    HOOK.set(Hook {
        init: init_fn,
        lookup: lookup_fn,
        global,
        mode,
    })
    .map_err(|_| InstallError::AlreadyInstalled)?;
    let detour: InitFn = init_detour;
    // SAFETY: the verified call in the exe's code, which stays loaded; no thread runs it yet (the caller's contract);
    // the detour takes the init's arguments and calls it.
    unsafe { call::retarget(init_call as *mut u8, init, detour as usize) }
        .map_err(InstallError::at("the physics init's call"))
}

fn hook() -> &'static Hook {
    // The detour and the lever run only after HOOK is set: the detour is reached through the call retargeted after
    // it, and the lever through the global the detour sets. Without the game's functions there is nothing to pass on
    // to.
    HOOK.get().unwrap_or_else(|| std::process::abort())
}

// # Safety
// Called from the init's call site, with the init's arguments.
unsafe extern "C-unwind" fn init_detour(physics: *mut c_void, argument: *mut c_void) {
    let hook = hook();
    let lever: ContactAddedFn = contact_added;
    let global = Global {
        slot: hook.global as *mut usize,
        lookup: hook.lookup as usize,
        lever: lever as usize,
    };
    // SAFETY: the game's own arguments, and the global the init stores to as found by discovery, in the exe's data
    // and mapped for good.
    unsafe {
        init_then_take_over(
            hook.init,
            physics,
            argument,
            global,
            &stats::TRIGGER_CONTACTS,
        );
    }
}

// # Safety
// Called by addContactPoint through the global, with the callback's arguments.
unsafe extern "C-unwind" fn contact_added(
    point: *mut u8,
    wrapper0: *const ObjectWrapper,
    part0: i32,
    index0: i32,
    wrapper1: *const ObjectWrapper,
    part1: i32,
    index1: i32,
) -> bool {
    let hook = hook();
    let lever = Lever {
        lookup: hook.lookup,
        mode: speed_up::lever(hook.mode),
        counters: &stats::TRIGGER_CONTACTS,
        flush_every: FLUSH_EVERY,
    };
    let call = Contact {
        point,
        wrappers: [wrapper0, wrapper1],
        parts: [part0, part1],
        indices: [index0, index1],
    };
    // SAFETY: the game's own arguments.
    unsafe { lever.run_on_thread(call) }
}
