//! Records which caller sent each motor command, for rule v2 of the motor hold.
//!
//! RotationalJoint's vf39 (setMotorVelocity) slots point at `record_entry`, and `record` notes for each joint whether
//! the call came from one of the game's two native hold loops before calling the game's vf39. Those loops send
//! speed = (setpoint - angle) * 40 every tick, so the rule judges a bearing they hold by that setpoint rather than by
//! its noisy speed. If the game frees a joint and reuses its address, the note stays until the next vf39 call on it.
//!
//! A call is identified by the return address it left on top of the stack, which `record_entry` passes to `record`.
//! Walking the stack for it instead (RtlCaptureStackBackTrace) cost ~0.3 core-ms a tick on a scene of 60 copies of
//! one large creation, where the game calls vf39 a few hundred times a tick.

use std::arch::naked_asm;
use std::collections::HashMap;
use std::mem;
use std::sync::{LazyLock, Mutex, OnceLock};

use crate::game::build::{SenderSites, return_rva};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::slot::{self, SwapError};

/// `RotationalJoint::setMotorVelocity(this, speed, impulse)`. "C-unwind": the game's vf39 is C++, and an exception it
/// throws passes through `record` to the game's own handler, as it did before the slot was redirected.
type SetMotorVelocityFn = unsafe extern "C-unwind" fn(*mut u8, f32, f32);

struct Recorder {
    original: SetMotorVelocityFn,
    /// The return addresses of the hold loops' vf39 calls.
    loop_returns: [usize; 2],
}

static RECORDER: OnceLock<Recorder> = OnceLock::new();
static FROM_LOOP: LazyLock<Mutex<HashMap<usize, bool>>> = LazyLock::new(Mutex::default);

/// Whether the joint's last vf39 call came from a hold loop; `None` before its first call, or without a recorder.
pub fn from_loop(joint: usize) -> Option<bool> {
    FROM_LOOP.lock().ok()?.get(&joint).copied()
}

pub(super) fn note(joint: usize, from_loop: bool) {
    // Nothing panics while the map is locked, so it is never poisoned; if it were, only the notes would be lost.
    if let Ok(mut map) = FROM_LOOP.lock() {
        map.insert(joint, from_loop);
    }
}

/// How many slots now record, how many refused, and the first refusal.
pub struct Installed {
    pub recording: usize,
    pub refused: usize,
    pub first_refusal: Option<(u32, SwapError)>,
}

/// Points every vtable slot discovery found holding vf39 (`sites.slots`) at `record_entry`. A slot that refuses keeps
/// the game's vf39, and the joints behind it are judged by rule v1's test instead. `_pinned` keeps `record_entry`
/// loaded for good.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`.
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &SenderSites,
) -> Result<Installed, InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let original = address(sites.set_motor_velocity.rva)?;
    let [first_loop, second_loop] = &sites.hold_loop_calls;
    let loop_returns = [
        address(return_rva(first_loop))?,
        address(return_rva(second_loop))?,
    ];
    let slots: Vec<(u32, usize)> = sites
        .slots
        .iter()
        .map(|&rva| address(rva).map(|slot| (rva, slot)))
        .collect::<Result<_, _>>()?;
    let recorder = Recorder {
        // SAFETY: discovery found vf39 at this address by its reference body; it has this signature.
        original: unsafe { mem::transmute::<usize, SetMotorVelocityFn>(original) },
        loop_returns,
    };
    RECORDER
        .set(recorder)
        .map_err(|_| InstallError::AlreadyInstalled)?;
    let entry: SetMotorVelocityFn = record_entry;
    let mut installed = Installed {
        recording: 0,
        refused: 0,
        first_refusal: None,
    };
    for (rva, slot) in slots {
        // SAFETY: a vtable slot in the exe's .rdata, which stays mapped; `record_entry` has vf39's signature and ends
        // up calling it.
        match unsafe { slot::swap(slot as *mut usize, original, entry as usize) } {
            Ok(()) => installed.recording += 1,
            Err(error) => {
                installed.refused += 1;
                installed.first_refusal.get_or_insert((rva, error));
            }
        }
    }
    Ok(installed)
}

// The code the slots point at: jumps to `record` with the call's return address added as a fourth argument in r9,
// which vf39's three arguments (rcx, xmm1, xmm2) leave unused. It jumps rather than calls so it never has a frame of
// its own: `record` returns straight to vf39's caller, and an unwind from the game's vf39 passes `record`'s frame and
// then the caller's.
//
// # Safety
// Called through a RotationalJoint vtable slot, as the game calls its vf39.
#[unsafe(naked)]
unsafe extern "C-unwind" fn record_entry(_joint: *mut u8, _speed: f32, _impulse: f32) {
    naked_asm!("mov r9, [rsp]", "jmp {record}", record = sym record);
}

// The note is made inside `catch_unwind`, like every hook's own work. Nothing in it is known to panic (a poisoned lock
// is handled, an allocation failure aborts), and a panic would only lose the note, never cross into the game's frames.
// The only unwind that crosses `record` is the game's own, from vf39.
//
// # Safety
// Entered from `record_entry` only, with vf39's arguments and the call's return address.
unsafe extern "C-unwind" fn record(
    joint: *mut u8,
    speed: f32,
    impulse: f32,
    return_address: usize,
) {
    let Some(recorder) = RECORDER.get() else {
        // `install` sets the recorder before any slot points here. Without it the game's vf39 is unknown, and the
        // motor command would be dropped silently.
        std::process::abort();
    };
    let from_loop = recorder.loop_returns.contains(&return_address);
    let address = joint as usize;
    let _ = std::panic::catch_unwind(|| note(address, from_loop));
    // SAFETY: the game's vf39, which the slot held before, called the way the game called this.
    unsafe { (recorder.original)(joint, speed, impulse) };
}

#[cfg(test)]
mod tests;
