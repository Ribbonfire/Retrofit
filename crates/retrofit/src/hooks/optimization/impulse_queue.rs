//! Passes a world's queued impulses to the next tick in one piece instead of copying them one by one.
//!
//! A world's physics has three queues of impulses, each an MSVC deque with one 128-byte block per impulse. `sent` takes
//! the impulses of the game's updates. `queued` takes those the running tick makes for the next one, such as the
//! water's push on every part of a creation. `held` is what the physics step reads. Once a tick the game's turn frees
//! every block of `held`, moves `sent` into it, and appends `queued` with a new block and a copy for each impulse. A
//! ship of 17 000 parts in the water costs as many frees, allocations and copies a tick, on the thread the frame waits
//! for: about 16 % of that wait on one such ship.
//!
//! The call of the turn is retargeted to `turn_detour`. It puts `sent`'s blocks in front of `queued`'s by swapping
//! block pointers, makes that buffer the new `sent`, and gives `queued` the blocks of the impulses the last step has
//! read. Then the game's own turn runs: it moves `sent` into `held`, finds `queued` empty and copies nothing. `held`
//! ends up with the same impulses in the same order. The game already keeps `queued`'s blocks between ticks; with the
//! lever there are two such buffers while a creation is in the water.
//!
//! The turn runs unchanged when `queued` is empty, when a queue is not laid out as the game's deques are, or when
//! `queued` has no room for `sent`'s impulses. In check mode it always does, and `held` is then compared with what the
//! exchange would have given.
//!
//! Nothing here logs: each turn bumps counters in `stats`, and the log writer thread reports them.

use std::mem;
use std::ptr;
use std::sync::OnceLock;

use crate::config::LeverMode;
use crate::game::build::ImpulseQueueSites;
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::call;
use crate::speed_up;
use crate::stats::{self, ImpulseQueueCounters};

mod check;
#[cfg(test)]
mod tests;

/// The three queues in the world's physics, as the turn reads them.
const SENT: usize = 0x200;
const HELD: usize = 0x278;
const QUEUED: usize = 0x2f0;

/// Four floats as their bits: the lever compares and never computes with them.
#[repr(C, align(16))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Vector([u32; 4]);

/// One impulse, a deque block of its own. The game copies the fields and leaves the padding.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub(super) struct Impulse {
    pub body: i32,
    pub vectors: [Vector; 6],
    pub flag: u8,
}

const _: () = assert!(size_of::<Impulse>() == 0x80);
const _: () = assert!(mem::offset_of!(Impulse, vectors) == 0x10);
const _: () = assert!(mem::offset_of!(Impulse, flag) == 0x70);

/// An MSVC deque of impulses: a ring of `slots` block pointers, `len` of them in use from `first` on. A slot out of use
/// holds null or a block kept for later.
#[repr(C)]
pub(super) struct Queue {
    proxy: usize,
    map: *mut *mut Impulse,
    slots: usize,
    first: usize,
    len: usize,
}

const _: () = assert!(size_of::<Queue>() == 0x28);

impl Queue {
    // Whether the fields are valid for one of the game's deques.
    fn is_sound(&self) -> bool {
        if self.map.is_null() {
            self.slots == 0 && self.len == 0
        } else {
            self.slots.is_power_of_two() && self.len <= self.slots
        }
    }

    // The slot of the impulse `at` places from the front. The ring must have a map, and `slots` be a power of two.
    fn slot(&self, at: usize) -> *mut *mut Impulse {
        self.map
            .wrapping_add(self.first.wrapping_add(at) & (self.slots - 1))
    }

    fn forget_impulses(&mut self) {
        self.first = 0;
        self.len = 0;
    }

    // Swaps the contents of two queues. Each keeps its own proxy, which points back at it.
    fn exchange(&mut self, other: &mut Self) {
        mem::swap(&mut self.map, &mut other.map);
        mem::swap(&mut self.slots, &mut other.slots);
        mem::swap(&mut self.first, &mut other.first);
        mem::swap(&mut self.len, &mut other.len);
    }
}

/// The result of a hand-over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Handover {
    /// `sent` now holds this many impulses, its own and then those of `queued`, and `queued` is empty.
    Handed(usize),
    /// Nothing was queued, so the turn has nothing to copy.
    Nothing,
    /// The queues are unchanged, and the turn copies.
    Refused,
}

/// Moves everything in `sent` and `queued` into `sent`, in that order, and `held`'s blocks into `queued`.
///
/// # Safety
/// The three are the game's live deques, or built like them: every slot in use points at an impulse. No other thread
/// uses them, and no iterator into them is used past the turn, which moves and empties them itself.
pub(super) unsafe fn hand_over(sent: &mut Queue, held: &mut Queue, queued: &mut Queue) -> Handover {
    if queued.len == 0 {
        return Handover::Nothing;
    }
    let ahead = sent.len;
    // The game grows a deque before its last slot fills, so a completely full one is not the game's.
    let fits = queued
        .len
        .checked_add(ahead)
        .is_some_and(|len| len < queued.slots);
    if !(sent.is_sound() && held.is_sound() && queued.is_sound() && fits) {
        return Handover::Refused;
    }
    for at in (0..ahead).rev() {
        let from = sent.slot(at);
        queued.first = queued.first.wrapping_sub(1) & (queued.slots - 1);
        // SAFETY: both slots are inside their maps (`slot`), and the maps are separate allocations. The slot in front
        // of `queued` is unused, since `fits` leaves room, so the swap loses no impulse.
        unsafe { ptr::swap(from, queued.slot(0)) };
        queued.len += 1;
    }
    let handed = queued.len;
    sent.forget_impulses();
    held.forget_impulses();
    sent.exchange(queued);
    queued.exchange(held);
    Handover::Handed(handed)
}

/// The game's turn: the world's physics.
type TurnFn = unsafe extern "C" fn(usize);

struct Hook {
    turn: TurnFn,
    mode: LeverMode,
}

// Set once, before the call reaches the detour.
static HOOK: OnceLock<Hook> = OnceLock::new();

/// Retargets the world update's call of the turn to the detour, which `_pinned` keeps loaded for good. `mode` is on or
/// check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no world runs yet, so no thread runs the call while
/// it is rewritten (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &ImpulseQueueSites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let site = image
        .address(sites.turn_call.rva)
        .ok_or(InstallError::OutsideImage)?;
    let turn = image
        .place(sites.turn.rva)
        .ok_or(InstallError::OutsideImage)?;
    // SAFETY: discovery matched the turn's whole body, which takes the world's physics and nothing else.
    let original = unsafe { mem::transmute::<usize, TurnFn>(turn) };
    HOOK.set(Hook {
        turn: original,
        mode,
    })
    .map_err(|_| InstallError::AlreadyInstalled)?;
    let detour: TurnFn = turn_detour;
    // SAFETY: the caller's contract. The detour has the turn's signature. The world update, whose body discovery
    // matched, reads only registers a call preserves after this one.
    unsafe { call::retarget(site.cast_mut(), turn, detour as usize) }
        .map_err(InstallError::at("the impulse queue's turn"))
}

// # Safety
// Called where the world's update calls the turn, with the turn's argument.
unsafe extern "C" fn turn_detour(physics: usize) {
    // The call reaches here only once HOOK is set; without the turn no impulse would ever be applied.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the game's own argument.
    unsafe {
        take_turn(
            physics,
            speed_up::lever(hook.mode),
            &stats::IMPULSE_QUEUE,
            hook.turn,
        );
    }
}

/// One turn: the lever's part, then the game's.
///
/// # Safety
/// `physics` is a live world's physics and `turn` the game's turn, called on the thread that updates the world.
pub(super) unsafe fn take_turn(
    physics: usize,
    mode: LeverMode,
    counters: &ImpulseQueueCounters,
    turn: TurnFn,
) {
    let queue = |offset: usize| (physics + offset) as *mut Queue;
    // SAFETY: the turn reads the same three deques at these offsets in the world's physics. Nothing else touches them
    // meanwhile, and the borrows end before the turn runs.
    let (sent, held, queued) =
        unsafe { (&mut *queue(SENT), &mut *queue(HELD), &mut *queue(QUEUED)) };
    match mode {
        LeverMode::Off => {}
        LeverMode::On => {
            // SAFETY: the game's live deques, as above.
            match unsafe { hand_over(sent, held, queued) } {
                Handover::Handed(impulses) => {
                    counters.handed.bump();
                    counters.impulses.add(impulses as u64);
                }
                Handover::Nothing => counters.empty.bump(),
                Handover::Refused => counters.refused.bump(),
            }
        }
        LeverMode::Check => {
            // SAFETY: as above.
            let expected = unsafe { check::expected(sent, held, queued) };
            // SAFETY: the game's own call.
            unsafe { turn(physics) };
            // SAFETY: the turn has returned, and `held` is a live deque again.
            check::compare(&expected, unsafe { &*queue(HELD) }, counters);
            return;
        }
    }
    // SAFETY: the game's own call, on deques that are still valid.
    unsafe { turn(physics) };
}
