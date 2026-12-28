//! Skips the ray along a thruster's flame when the thruster has nothing to show.
//!
//! Every tick each creative thruster casts a ray along its flame; the upgradeable ones are another class and cast none.
//! The hit has one use: placing the effect shown where the flame strikes something, and starting it, which happens only
//! while the flame's own effect plays. An idle thruster casts the ray all the same. On a machine with 224 thrusters
//! standing still, those rays are half of the server's tick.
//!
//! The lever retargets the ray's call. While the flame does not play and the strike effect has no instance left, not
//! even one fading out, the ray's result only changes fields of the effect that the same function rewrites before it
//! starts the effect. The detour then reports a hit of a kind the function ignores, and the function returns at once.
//!
//! The ray's call does not carry the thruster, so the thruster's step is hooked in the vtable as well and records it.
//!
//! In check mode every ray is cast, and a ray the lever would have skipped counts as a difference if its strike effect
//! shows after the step.

use std::cell::Cell;
use std::ffi::c_void;
use std::mem;
use std::ptr;
use std::sync::OnceLock;

use crate::config::LeverMode;
use crate::game::build::ThrusterRaySites;
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::{call, slot};
use crate::speed_up;
use crate::stats::{self, ThrusterRayCounters};

#[cfg(test)]
mod tests;

/// The thruster's controller. Only the fields read here are named.
#[repr(C)]
struct Thruster {
    _before: [u8; 0x2e8],
    /// The flame's effect; its reference count follows.
    flame: *const Effect,
    _flame_count: usize,
    /// The effect shown where the flame strikes something.
    strike: *const Effect,
}

/// An effect, as far as it is read here.
#[repr(C)]
struct Effect {
    _before: [u8; 0xe8],
    /// A byte of flags for each instance.
    first: *const u8,
    last: *const u8,
    _between: [u8; 0x130 - 0xf8],
    state: u8,
}

/// The bit of an effect's state with which the game leaves all its instances alone.
const GONE: u8 = 0x80;

/// The bit of an instance that ended. The game's own writes pass such an instance by.
const ENDED: u8 = 4;

const _: () = {
    assert!(mem::offset_of!(Thruster, flame) == 0x2e8);
    assert!(mem::offset_of!(Thruster, strike) == 0x2f8);
    assert!(mem::offset_of!(Effect, first) == 0xe8);
    assert!(mem::offset_of!(Effect, last) == 0xf0);
    assert!(mem::offset_of!(Effect, state) == 0x130);
};

type StepFn = unsafe extern "C-unwind" fn(*const Thruster);
/// Arguments: the world, the ray, the hit to fill, a register the function does not read, the mask of what may be hit,
/// and a flag of the ray.
type RayFn =
    unsafe extern "C-unwind" fn(*mut c_void, *const c_void, *mut c_void, usize, u32, u8) -> bool;
type PlaysFn = unsafe extern "C-unwind" fn(*const Effect) -> bool;

#[derive(Clone, Copy)]
struct Game {
    step: StepFn,
    ray: RayFn,
    plays: PlaysFn,
}

struct Hook {
    game: Game,
    mode: LeverMode,
}

// Set once, before the slot and the call reach the detours.
static HOOK: OnceLock<Hook> = OnceLock::new();

thread_local! {
    /// The step this thread is running.
    static STEP: Cell<Step> = const { Cell::new(Step::NONE) };
}

#[derive(Clone, Copy)]
struct Step {
    /// Null outside of a step.
    thruster: *const Thruster,
    /// Check mode: a ray was cast that the lever would have skipped.
    needless: bool,
}

impl Step {
    const NONE: Self = Self {
        thruster: ptr::null(),
        needless: false,
    };
}

/// Points the thruster's vtable slot for its step, and the step's call of the ray, at the detours, which `_pinned`
/// keeps loaded for good. `mode` is on or check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no world runs yet, so no thread runs the call or
/// calls through the slot while they are rewritten (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &ThrusterRaySites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let step = address(sites.step_rva)?;
    let step_slot = address(sites.step_slot_rva)?;
    let ray = address(sites.ray.rva)?;
    let ray_call = address(sites.ray_call.rva)?;
    let plays = address(sites.plays.rva)?;
    // SAFETY: discovery found each function by its reference body, and it has the type named.
    let game = unsafe {
        Game {
            step: mem::transmute::<usize, StepFn>(step),
            ray: mem::transmute::<usize, RayFn>(ray),
            plays: mem::transmute::<usize, PlaysFn>(plays),
        }
    };
    HOOK.set(Hook { game, mode })
        .map_err(|_| InstallError::AlreadyInstalled)?;
    let step_detour: StepFn = step_detour;
    // SAFETY: the caller's contract. The slot is in the exe's image, which stays mapped, and the detour has the
    // signature of the function it replaces.
    unsafe { slot::swap(step_slot as *mut usize, step, step_detour as usize) }
        .map_err(InstallError::at("the thruster's step"))?;
    let ray_detour: RayFn = ray_detour;
    // SAFETY: the caller's contract. The detour takes the function's arguments.
    unsafe { call::retarget(ray_call as *mut u8, ray, ray_detour as usize) }
        .map_err(InstallError::at("the thruster's ray"))
}

// # Safety
// Called through the thruster's vtable, with the thruster.
unsafe extern "C-unwind" fn step_detour(thruster: *const Thruster) {
    // Set before the slot was swapped.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the game's own argument.
    unsafe { step(&hook.game, &stats::THRUSTER_RAY, thruster) }
}

// # Safety
// Called in place of the ray in a thruster's step, with that call's arguments.
unsafe extern "C-unwind" fn ray_detour(
    world: *mut c_void,
    along: *const c_void,
    hit: *mut c_void,
    unread: usize,
    mask: u32,
    flag: u8,
) -> bool {
    // Set before the call was retargeted.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the game's own arguments.
    let by_game = || unsafe { (hook.game.ray)(world, along, hit, unread, mask, flag) };
    // SAFETY: called from the step of the thruster recorded on this thread.
    unsafe {
        ray(
            &hook.game,
            speed_up::lever(hook.mode),
            &stats::THRUSTER_RAY,
            by_game,
        )
    }
}

/// Runs a thruster's step with the thruster recorded for its ray. In check mode, counts whether the strike effect shows
/// after a ray the lever would have skipped.
///
/// # Safety
/// `thruster` is live, and this is the thread that steps it.
unsafe fn step(game: &Game, counters: &ThrusterRayCounters, thruster: *const Thruster) {
    /// Clears the recorded step, on unwinding too.
    struct Forget;
    impl Drop for Forget {
        fn drop(&mut self) {
            STEP.set(Step::NONE);
        }
    }
    let forget = Forget;
    STEP.set(Step {
        thruster,
        needless: false,
    });
    // SAFETY: the caller's contract.
    unsafe { (game.step)(thruster) };
    let needless = STEP.get().needless;
    drop(forget);
    if needless {
        // SAFETY: as above.
        if unsafe { shows((*thruster).strike) } {
            counters.differed.bump();
        } else {
            counters.equal.bump();
        }
    }
}

/// Answers a thruster's ray: casts it with `by_game`, or returns true, a hit, without casting it.
///
/// # Safety
/// Called on the thread that runs `step`, if one is running; `by_game` casts the ray.
unsafe fn ray(
    game: &Game,
    mode: LeverMode,
    counters: &ThrusterRayCounters,
    by_game: impl FnOnce() -> bool,
) -> bool {
    let step = STEP.get();
    if mode == LeverMode::Off || step.thruster.is_null() {
        return by_game();
    }
    counters.rays.bump();
    // SAFETY: the thruster whose step is running. The step creates both effects before the ray, or goes without them.
    let seen = unsafe {
        let Thruster { flame, strike, .. } = &*step.thruster;
        (!flame.is_null() && (game.plays)(*flame)) || shows(*strike)
    };
    if seen {
        return by_game();
    }
    counters.left_out.bump();
    if mode == LeverMode::Check {
        STEP.set(Step {
            needless: true,
            ..step
        });
        return by_game();
    }
    // The step initialized the hit with kind 0, and it only acts on kinds 2 and 3.
    true
}

/// Whether an effect has an instance that has not ended: one playing or fading out.
///
/// # Safety
/// `effect` is null or a live effect, and only this thread adds or removes its instances meanwhile.
unsafe fn shows(effect: *const Effect) -> bool {
    if effect.is_null() {
        return false;
    }
    // SAFETY: the caller's contract. The flags are read byte by byte, as the game reads them.
    unsafe {
        let Effect {
            first, last, state, ..
        } = &*effect;
        if state & GONE != 0 {
            return false;
        }
        let mut at = *first;
        while at != *last {
            if at.read_volatile() & ENDED == 0 {
                return true;
            }
            at = at.add(1);
        }
    }
    false
}
