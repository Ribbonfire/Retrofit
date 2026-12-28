//! Skips the contact test for a pair whose contacts the game would drop anyway.
//!
//! `PhysicsBase::hasContact` tests whether an object would touch anything at a given place, and takes a set of objects
//! to ignore. For a creation carried on the lift that happens once a frame. The first test uses one box as large as the
//! creation and ignores the creation itself, which still stands where it was picked up. While the box overlaps it,
//! Bullet computes the contacts with every part the box meets, and the callback drops each contact because one of the
//! two objects is in its set. For a building of 28 870 parts that is most of a 50 ms frame.
//!
//! The lever hooks the call that tests one pair (`contactPairTest`) and searches the set for both objects first. If
//! either is in it, the call could only produce contacts that are dropped, and it frees whatever it allocates for them,
//! so it is skipped.
//!
//! In check mode the pair is tested all the same, and calls that change the answer are counted.

use std::ffi::c_void;
use std::mem;
use std::sync::OnceLock;

use crate::config::LeverMode;
use crate::game::build::IgnoredTouchSites;
use crate::game::bullet::question::AnyContact;
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::call;
use crate::speed_up;
use crate::stats::{self, IgnoredTouchCounters};

#[cfg(test)]
mod tests;

/// `btCollisionWorld::contactPairTest`. Takes the world, the two objects and the callback.
type PairFn =
    unsafe extern "C-unwind" fn(*mut c_void, *const c_void, *const c_void, *mut AnyContact);

/// The game's function, and the vtable of the one callback class the lever handles.
struct Game {
    pair: PairFn,
    callback_table: usize,
}

struct Hook {
    game: Game,
    mode: LeverMode,
}

// Set once, before the call reaches the detour.
static HOOK: OnceLock<Hook> = OnceLock::new();

/// Points the game's call of `contactPairTest` at the detour, which `_pinned` keeps loaded for good. `mode` is on or
/// check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no thread runs the call yet (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &IgnoredTouchSites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let pair = address(sites.pair.rva)?;
    let pair_call = address(sites.pair_call.rva)?;
    let game = Game {
        // SAFETY: the address is the function discovery found by its reference body, with the type named.
        pair: unsafe { mem::transmute::<usize, PairFn>(pair) },
        callback_table: address(sites.callback_vtable_rva)?,
    };
    HOOK.set(Hook { game, mode })
        .map_err(|_| InstallError::AlreadyInstalled)?;
    let detour: PairFn = pair_detour;
    // SAFETY: the caller's contract. The detour takes the function's arguments.
    unsafe { call::retarget(pair_call as *mut u8, pair, detour as usize) }
        .map_err(InstallError::at("the contact test of a pair"))
}

// # Safety
// Called from the call site of `contactPairTest`, with the call's arguments.
unsafe extern "C-unwind" fn pair_detour(
    world: *mut c_void,
    asked: *const c_void,
    met: *const c_void,
    callback: *mut AnyContact,
) {
    // Set before the call was retargeted.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    let mode = speed_up::lever(hook.mode);
    // SAFETY: the game's own arguments.
    unsafe {
        work_out(
            &hook.game,
            mode,
            &stats::IGNORED_TOUCH,
            (world, asked, met, callback),
        );
    }
}

/// Tests one pair, or skips it.
///
/// # Safety
/// The game's arguments for `contactPairTest`, on its calling thread.
unsafe fn work_out(
    game: &Game,
    mode: LeverMode,
    counters: &IgnoredTouchCounters,
    (world, asked, met, callback): (*mut c_void, *const c_void, *const c_void, *mut AnyContact),
) {
    // SAFETY: the caller's contract.
    let by_game = || unsafe { (game.pair)(world, asked, met, callback) };
    // SAFETY: as above. A callback begins with its vtable.
    if mode == LeverMode::Off || unsafe { (*callback).table } != game.callback_table {
        return by_game();
    }
    counters.met.bump();
    // SAFETY: as above. Only this thread uses the callback and its set.
    let left_out = unsafe { (*callback).leaves_out(asked) || (*callback).leaves_out(met) };
    if !left_out {
        return by_game();
    }
    counters.left_out.bump();
    if mode == LeverMode::Check {
        // SAFETY: as above.
        let touched = || unsafe { (*callback).touched };
        let before = touched();
        by_game();
        if touched() == before {
            counters.equal.bump();
        } else {
            counters.differed.bump();
        }
    }
}
