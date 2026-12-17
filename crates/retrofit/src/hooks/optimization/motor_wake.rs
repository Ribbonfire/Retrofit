//! The motor hold: lets a resting creation with joint motors go to sleep.
//!
//! A joint motor wakes its bodies every tick (RotationalJoint::vf27 calls `btCollisionObject::activate` on rbA and
//! rbB, PistonJoint::vf27 on rbB), which keeps a resting creation awake for as long as it stands. activate's entry
//! jumps to a stub (`thunk`) that calls `decide` at those three call sites. A joint that rule v4 (`rule`) finds holding
//! gets its wake dropped, so Bullet's own deactivation decides whether its island sleeps, as it does for a welded
//! creation.
//!
//! `hold=measure` judges and counts every wake but drops none. A panic in the decision turns the hold off for the rest
//! of the session, and every later wake is the game's own. While the player's switch (`speed_up`) is off every wake is
//! kept, and the hold judges each joint from scratch once it is on again.

pub mod rule;
#[cfg(test)]
mod test_activate;
mod thunk;

use std::mem;
use std::ops::Range;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use rule::{Command, Joints, Kind};

use super::motor_sender;
use crate::game::build::{BEARING, HoldSites, PISTON, return_rva};
use crate::game::image::Image;
use crate::game::joints;
use crate::game::tick;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::code;
use crate::patch::keep::call_keeping_registers;
use crate::patch::stub::{self, JumpedFrom};
use crate::speed_up;
use crate::stats::{self, HoldCounters};

/// Set when the hold stops for the rest of the session: the decision panicked, or the kill switch tripped.
static HOLD_OFF: AtomicBool = AtomicBool::new(false);

/// Keeps every wake from now on, as the game does (used by the kill switch).
pub fn turn_off() {
    HOLD_OFF.store(true, Ordering::Relaxed);
}

/// Forgets every joint's history so the hold judges each one from scratch. Called before the hold runs again after the
/// player had the speed-ups off (`speed_up`), since it saw none of the joints' wakes meanwhile.
pub fn forget_joints() {
    if let Some(hold) = HOLD.get()
        && let Ok(mut joints) = hold.joints.lock()
    {
        joints.forget();
    }
}

static HOLD: OnceLock<Hold> = OnceLock::new();

/// The function the stub calls; returning true drops the wake.
type DecideFn = unsafe extern "C" fn(u32, usize, usize) -> bool;
/// `btHingeConstraint::getHingeAngle(this)`.
type HingeAngleFn = unsafe extern "C" fn(usize) -> f32;

/// What the decision reads, fixed at install.
struct Hold {
    /// Drop the wakes of holding joints (`hold=on`), or only judge them (`hold=measure`).
    dropping: bool,
    /// The address of the game's three tick counters.
    tick_counters: usize,
    hinge_angle: HingeAngleFn,
    joints: Mutex<Joints>,
}

/// Redirects activate's entry to the hold's stub and returns the stub's own code range for the fault watch: all of it
/// except the copy of activate at its end, which every caller in the game runs, so a fault there is the caller's.
/// `dropping` is false for `hold=measure`. `_pinned` keeps `decide` loaded for good. A stub published for an entry
/// that then refuses the jump stays unused, since published code is never freed.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs activate while its entry is
/// written (`code::write_jump`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &HoldSites,
    dropping: bool,
) -> Result<Range<usize>, InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let entry = address(sites.activate.rva)?;
    let decide: DecideFn = decide_entry;
    let targets = thunk::Targets {
        decide: decide as usize,
        bearing_a_return: address(return_rva(&sites.bearing_wake_a))?,
        bearing_b_return: address(return_rva(&sites.bearing_wake_b))?,
        piston_return: address(return_rva(&sites.piston_wake))?,
    };
    // SAFETY: discovery found getHingeAngle at this address by its reference body; it has this signature.
    let hinge_angle =
        unsafe { mem::transmute::<usize, HingeAngleFn>(address(sites.hinge_angle.rva)?) };
    let hold = Hold {
        dropping,
        tick_counters: address(sites.tick_counters_rva)?,
        hinge_angle,
        joints: Mutex::new(Joints::default()),
    };
    HOLD.set(hold).map_err(|_| InstallError::AlreadyInstalled)?;
    // SAFETY: the caller's contract: discovery read the entry's bytes and checked the three wakes' calls to it.
    unsafe { patch_entry(entry, &sites.activate.bytes, targets) }
}

// Redirects the leaf function at `entry`, whose bytes are `bytes`, to a stub that runs those bytes for every caller
// except the wakes named in `targets`.
//
// # Safety
// `entry` is the entry of a leaf function without unwind data in a loaded image, holding `bytes`, which touch only
// rcx's fields and jump only within themselves; the wakes in `targets` call it with the joint and hinge in the
// registers `thunk` reads; no other thread runs it while its entry is written.
unsafe fn patch_entry(
    entry: usize,
    bytes: &[u8],
    targets: thunk::Targets,
) -> Result<Range<usize>, InstallError> {
    let thunk = thunk::assemble(bytes, targets);
    // SAFETY: the caller's contract: every call reaches the stub with the return address on top of the stack.
    let stub = unsafe { stub::publish(&thunk.code, &thunk.frames, JumpedFrom::LeafEntry(entry)) }
        .map_err(InstallError::at("the activate stub"))?;
    // SAFETY: the caller's contract; the stub takes the leaf's registers and stack as its callers leave them.
    unsafe { code::write_jump(entry as *mut u8, bytes, stub) }
        .map_err(InstallError::at("activate's entry"))?;
    Ok(stub..stub + thunk.copy)
}

// What the stub calls: `decide`, with the registers activate leaves alone preserved for its caller (`thunk`).
//
// # Safety
// As for `decide`.
#[unsafe(naked)]
unsafe extern "C" fn decide_entry(_kind: u32, _joint: usize, _hinge: usize) -> bool {
    call_keeping_registers!(decide_entry => decide)
}

// # Safety
// The stub passes one of its wake kinds, the joint whose vf27 is running and, for a bearing, its hinge.
unsafe extern "C" fn decide(kind: u32, joint: usize, hinge: usize) -> bool {
    let counters = &stats::HOLD;
    guarded(&HOLD_OFF, &speed_up::PAUSED, counters, || {
        // Set by `install` before activate's entry is patched.
        HOLD.get().is_some_and(|hold| {
            // SAFETY: the caller's contract.
            unsafe { hold.decide(kind, joint, hinge, counters) }
        })
    })
}

// Runs `decide` unless the hold is off or the player has the speed-ups off. A panic in it keeps the wake and turns the
// hold off.
fn guarded(
    off: &AtomicBool,
    paused: &AtomicBool,
    counters: &HoldCounters,
    decide: impl FnOnce() -> bool,
) -> bool {
    if off.load(Ordering::Relaxed) {
        counters.kept_off.bump();
        return false;
    }
    if paused.load(Ordering::Relaxed) {
        counters.kept_paused.bump();
        return false;
    }
    // Unwind safety: a panic leaves at most one joint's history half-updated, and the hold is off before the thread
    // returns to the game, so nothing reads it again.
    panic::catch_unwind(AssertUnwindSafe(decide)).unwrap_or_else(|_| {
        off.store(true, Ordering::Relaxed);
        counters.panicked.bump();
        false
    })
}

impl Hold {
    // Whether to drop the wake.
    //
    // # Safety
    // As for `decide`; `self` belongs to the loaded exe.
    unsafe fn decide(
        &self,
        kind: u32,
        joint: usize,
        hinge: usize,
        counters: &HoldCounters,
    ) -> bool {
        let now = self.tick();
        // A poisoned lock means a panic, which turned the hold off before this call could happen.
        let Ok(mut joints) = self.joints.lock() else {
            return false;
        };
        let holding = match kind {
            thunk::BEARING_B => {
                counters.bearing_second.bump();
                joints.second_wake(joint, now)
            }
            thunk::BEARING_A => {
                // SAFETY: the caller's contract: a RotationalJoint whose vf27 is running, and its hinge.
                let (motor, angle) = unsafe {
                    (
                        joints::bearing_motor(joint, &BEARING),
                        (self.hinge_angle)(hinge),
                    )
                };
                let loop_sent = motor_sender::from_loop(joint) == Some(true);
                let judged = joints.judge(
                    joint,
                    Kind::Bearing,
                    now,
                    &Command::from(&motor),
                    f64::from(angle),
                    loop_sent,
                );
                counters.bearing_judged.bump();
                if judged.holding {
                    counters.bearing_holding.bump();
                    if judged.by_setpoint {
                        counters.bearing_by_setpoint.bump();
                    }
                }
                judged.holding
            }
            thunk::PISTON => {
                // SAFETY: the caller's contract: a PistonJoint whose vf27 is running.
                let motor = unsafe { joints::piston_motor(joint, &PISTON) };
                let judged = joints.judge(
                    joint,
                    Kind::Piston { id: motor.id },
                    now,
                    &Command::from(&motor),
                    f64::from(motor.length),
                    false,
                );
                counters.piston_judged.bump();
                if judged.holding {
                    counters.piston_holding.bump();
                }
                judged.holding
            }
            _ => false,
        };
        counters.set_joints(joints.len(), joints.worlds_left());
        let dropped = holding && self.dropping;
        if dropped {
            if kind == thunk::PISTON {
                counters.piston_dropped.bump();
            } else {
                counters.bearing_dropped.bump();
            }
        }
        dropped
    }

    // The game's tick; a stale read only judges the joint one tick late.
    fn tick(&self) -> u32 {
        // SAFETY: discovery found the counters at this address.
        unsafe { tick::read(self.tick_counters) }
    }
}

#[cfg(test)]
mod tests;
