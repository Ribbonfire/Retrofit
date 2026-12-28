//! Cuts the weld tool's per-frame check of a creation down to one part of each kind.
//!
//! While a player points the weld tool at a creation, the game loops over all the parts of all its bodies every frame
//! and stops at the first that cannot be welded. For each part it looks up the body and, by uuid, the kind. For a
//! building of 29 000 parts that takes more than 3 ms a frame. The answer depends only on the part's body and kind, the
//! same fact `lift_aim` relies on, so one part of each kind is enough.
//!
//! The loop is inside the tool's own function, so the lever hooks the one call in it, which reads a part's flags. For
//! the first part of a body the detour checks one part of each kind in that body and returns their combined answer. If
//! one of them cannot be welded, the game stops there, as it would have done at that part. Otherwise the calls that
//! follow are for the rest of the same list, in order, and get the same answer without reading the part.
//!
//! In check mode the tool gets the game's answer for each part, and their combined result is compared with the lever's.

use std::cell::RefCell;
use std::mem;
use std::ptr;
use std::sync::OnceLock;

use crate::config::LeverMode;
use crate::game::build::WeldAimSites;
use crate::game::creation::{Shape, ShapeFlagsFn, Shared};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::optimization::kinds::{Met, fetch};
use crate::module::Pinned;
use crate::patch::call;
use crate::speed_up;
use crate::stats::{self, WeldAimCounters};

#[cfg(test)]
mod tests;

/// The bit in a shape's flags that keeps it from being welded, the only one the tool reads.
const NOT_WELDABLE: u8 = 1 << 1;

/// How far ahead of its turn a shape's record is fetched from memory. The shape itself, which says where the record is, is
/// fetched twice as far ahead.
const AHEAD: usize = 16;

struct Hook {
    flags: ShapeFlagsFn,
    mode: LeverMode,
}

// Set once, before the call reaches the detour.
static HOOK: OnceLock<Hook> = OnceLock::new();

thread_local! {
    static WALK: RefCell<Walk> = const { RefCell::new(Walk::new()) };
}

/// Points the weld tool's call for a part's flags at the detour, which `_pinned` keeps loaded for good. `mode` is on or
/// check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no world runs yet, so no thread runs the call while
/// it is rewritten (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &WeldAimSites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let place = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let function = place(sites.shape_flags.rva)?;
    let site = place(sites.flags_call.rva)?;
    // SAFETY: discovery matched the function's whole body, which fixes the arguments it takes.
    let flags = unsafe { mem::transmute::<usize, ShapeFlagsFn>(function) };
    HOOK.set(Hook { flags, mode })
        .map_err(|_| InstallError::AlreadyInstalled)?;
    let detour: ShapeFlagsFn = detour;
    // SAFETY: the caller's contract. The detour has the signature of the function it replaces.
    unsafe { call::retarget(site as *mut u8, function, detour as usize) }
        .map_err(InstallError::at("the weld tool's read of a part's flags"))
}

// # Safety
// Called where the weld tool reads a part's flags, with the call's arguments.
unsafe extern "C-unwind" fn detour(shape: *const Shape, room: *mut u8) -> *const u8 {
    // Set before the call was retargeted.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    let mode = speed_up::lever(hook.mode);
    if mode == LeverMode::Off {
        // SAFETY: the game's own arguments.
        return unsafe { (hook.flags)(shape, room) };
    }
    WALK.with_borrow_mut(|walk| {
        // SAFETY: the game's own arguments. The tool loops over the lists of bodies it holds, which do not change
        // meanwhile.
        unsafe { walk.answer(hook.flags, mode, &stats::WELD_AIM, shape, room) }
    })
}

/// The tool's position in a body's list of parts.
struct Walk {
    /// The list entry the tool should ask about next, and the end of the list. Equal outside of a walk.
    next: *const Shared<Shape>,
    end: *const Shared<Shape>,
    /// The lever's answer for the body being walked: whether all of it can be welded.
    ours: bool,
    met: Met,
}

impl Walk {
    const fn new() -> Self {
        Self {
            next: ptr::null(),
            end: ptr::null(),
            ours: false,
            met: Met::new(),
        }
    }

    fn stop(&mut self) {
        (self.next, self.end) = (ptr::null(), ptr::null());
    }

    /// Writes the flags of `shape` to `room` and returns `room`. Only the bit the tool reads is reliable.
    ///
    /// # Safety
    /// `flags` is the game's function, and `shape` and `room` are its arguments. The shape's body is live, and its list
    /// does not change until the tool has walked it or stopped at a part that cannot be welded.
    unsafe fn answer(
        &mut self,
        flags: ShapeFlagsFn,
        mode: LeverMode,
        counters: &WeldAimCounters,
        shape: *const Shape,
        room: *mut u8,
    ) -> *const u8 {
        // SAFETY: the caller's contract: between `next` and `end` lies what is left of a list that has not changed.
        let follows =
            self.next != self.end && ptr::eq(unsafe { (*self.next).object }.cast_const(), shape);
        // SAFETY: the caller's contract.
        if !follows && !unsafe { self.start(flags, counters, shape) } {
            counters.others.bump();
            self.stop();
            // SAFETY: the caller's contract.
            return unsafe { flags(shape, room) };
        }
        // SAFETY: `next` is an entry of the list, so one past it is another entry or the end.
        self.next = unsafe { self.next.add(1) };
        if mode == LeverMode::On {
            if !self.ours {
                self.stop();
            }
            // SAFETY: the caller's contract. `room` holds one byte.
            unsafe { *room = if self.ours { 0 } else { NOT_WELDABLE } };
            return room;
        }
        // SAFETY: the caller's contract.
        let answer = unsafe { flags(shape, room) };
        // SAFETY: the game returns the room it was given.
        let weldable = unsafe { *answer } & NOT_WELDABLE == 0;
        if !weldable || self.next == self.end {
            if weldable == self.ours {
                counters.equal.bump();
            } else {
                counters.differed.bump();
            }
            self.stop();
        }
        answer
    }

    /// Checks one part of each kind in the body of `shape` and starts a walk there. Returns false if the shape is not
    /// the first in its body's list, or if a part in the list has no record or names another body, whose flags it would
    /// then have.
    ///
    /// # Safety
    /// As for `answer`.
    unsafe fn start(
        &mut self,
        flags: ShapeFlagsFn,
        counters: &WeldAimCounters,
        shape: *const Shape,
    ) -> bool {
        // SAFETY: the caller's contract.
        let body = unsafe { (*shape).body.object };
        if body.is_null() {
            return false;
        }
        // SAFETY: the caller's contract.
        let all = unsafe { (*body).shapes() };
        if !all
            .first()
            .is_some_and(|first| ptr::eq(first.object.cast_const(), shape))
        {
            return false;
        }
        self.met.forget();
        self.ours = true;
        let mut kinds = 0;
        for (number, shape) in all.iter().enumerate() {
            fetch_ahead(all, number);
            // SAFETY: a shape in a live body's list is live.
            let (part, holder) = unsafe { ((*shape.object).part, (*shape.object).body.object) };
            if part.is_null() || !ptr::eq(holder, body) {
                return false;
            }
            // SAFETY: a live shape's record is its own and lives with it.
            if self.ours && self.met.is_new(unsafe { (*part).kind }) {
                kinds += 1;
                let mut room = 0;
                // SAFETY: a live shape, and room for one byte.
                self.ours = unsafe { *flags(shape.object, &mut room) } & NOT_WELDABLE == 0;
            }
        }
        counters.bodies.bump();
        counters.parts.add(all.len() as u64);
        counters.kinds.add(kinds);
        let bounds = all.as_ptr_range();
        (self.next, self.end) = (bounds.start, bounds.end);
        true
    }
}

fn fetch_ahead(all: &[Shared<Shape>], number: usize) {
    if let Some(far) = all.get(number + 2 * AHEAD) {
        // SAFETY: a shape in a body's list is live. Only the fields' places are taken here.
        let (part, body) =
            unsafe { (&raw const (*far.object).part, &raw const (*far.object).body) };
        fetch(part);
        fetch(body);
    }
    if let Some(near) = all.get(number + AHEAD) {
        // SAFETY: a shape in a body's list is live.
        fetch(unsafe { (*near.object).part });
    }
}
