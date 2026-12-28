//! Skips a lamp's per-frame update while its light has not moved.
//!
//! Every frame the game walks the controllers of a world, and each lamp looks up its body twice, multiplies the body's
//! transform by its own transform in the body and passes the result to its effect. A big machine has a thousand lamps.
//! Most of the time goes to cache misses, and the result is nearly always that of the previous frame.
//!
//! The lever replaces the lamps' update function in their vtables and keeps each lamp's inputs and result. A lamp is
//! skipped when every input is the same, bit for bit, and the effect still holds that result. All the skipped call
//! would have done is raise a counter that tells the renderer to read the effect's place again. Elsewhere the game does
//! not raise it either when a place stays the same.
//!
//! The calls of the walk are hooked too, so that the lever itself reads each body's transform once per walk. The walk's
//! order is the same every frame, which lets the lever prefetch the memory of the lamps coming up.
//!
//! In check mode the game updates every lamp, and its result is compared with the one kept.
//!
//! Nothing here logs: a walk adds its counts to `stats` when it ends.

use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem;
use std::ptr;
use std::sync::{Mutex, OnceLock, TryLockError};

use crate::config::LeverMode;
use crate::game::build::LightPlaceSites;
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::{call, slot};
use crate::speed_up;
use crate::stats::{self, LightPlaceCounters};

#[cfg(test)]
mod tests;

/// The fields of a lamp's controller that are read here.
#[repr(C)]
struct Lamp {
    _before: [u8; 0x48],
    part: *const Part,
    _between: [u8; 0x150 - 0x50],
    /// Null for a lamp that shows nothing yet.
    effect: *const Effect,
    _then: [u8; 0x179 - 0x158],
    /// Whether the body is fixed in the world, as a building is. The light then waits until the body is ready.
    fixed: bool,
}

#[repr(C)]
struct Part {
    _before: [u8; 0x30],
    /// The cell of the body the part is in, and two of its axes.
    cell: [i32; 9],
    _then: u32,
    kind: *const Kind,
    _between: [u8; 0x80 - 0x60],
    /// Null for a part that is not on a body yet, for which the game looks the body up.
    body: *const BodyObject,
}

/// A body: what is read here is in its vtable.
#[repr(C)]
struct BodyObject {
    vtable: *const BodyTable,
}

#[repr(C)]
struct BodyTable {
    _before: [usize; 30],
    ready: AskFn,
    leaving: AskFn,
}

#[repr(C)]
struct Kind {
    _before: [u8; 0x30],
    /// The middle of the part, from its cell.
    middle: [u32; 3],
}

#[repr(C)]
struct Effect {
    _before: [u8; 0x18],
    /// What the effect is fixed to; -1 for one that is told its place.
    fixed_to: i32,
    _between: [u8; 0x44 - 0x1c],
    /// A point and a turn, compared as bits.
    place: Answer,
    _then: [u8; 0x130 - 0x60],
    state: u8,
}

/// The bit of an effect's state with which it takes no place any more.
const GONE: u8 = 0x80;

type Answer = [u32; 7];
/// A body's place, compared as bits.
type BodyPlace = [u32; 16];

const _: () = {
    assert!(mem::offset_of!(Lamp, part) == 0x48);
    assert!(mem::offset_of!(Lamp, effect) == 0x150);
    assert!(mem::offset_of!(Lamp, fixed) == 0x179);
    assert!(mem::offset_of!(BodyTable, ready) == 0xf0);
    assert!(mem::offset_of!(BodyTable, leaving) == 0xf8);
    assert!(mem::offset_of!(Part, cell) == 0x30);
    assert!(mem::offset_of!(Part, kind) == 0x58);
    assert!(mem::offset_of!(Part, body) == 0x80);
    assert!(mem::offset_of!(Kind, middle) == 0x30);
    assert!(mem::offset_of!(Effect, fixed_to) == 0x18);
    assert!(mem::offset_of!(Effect, place) == 0x44);
    assert!(mem::offset_of!(Effect, state) == 0x130);
};

/// Takes the controllers of a world and the seconds since the last frame.
type WalkFn = unsafe extern "C-unwind" fn(*mut c_void, f32);
type LampFn = unsafe extern "C-unwind" fn(*const Lamp, f32);
type AskFn = unsafe extern "C-unwind" fn(*const BodyObject) -> bool;
/// Writes a body's transform and returns the pointer it was given.
type BodyPlaceFn = unsafe extern "C-unwind" fn(*const BodyObject, *mut BodyPlace) -> *mut BodyPlace;

#[derive(Clone, Copy)]
struct Game {
    walk: WalkFn,
    lamp: LampFn,
    body_place: BodyPlaceFn,
}

struct Hook {
    game: Game,
    mode: LeverMode,
}

// Set once, before the calls and the slots reach the detours.
static HOOK: OnceLock<Hook> = OnceLock::new();

/// The lamps of each world, by the address of its controllers. Only the walking thread takes the lock, for the whole
/// walk.
static WORLDS: Mutex<Vec<World>> = Mutex::new(Vec::new());

/// More worlds than are ever loaded. Beyond that everything kept is dropped, which costs two frames of full work.
const WORLDS_KEPT: usize = 32;

thread_local! {
    /// The walk running on this thread, null outside of one.
    static WALK: Cell<*mut Walk> = const { Cell::new(ptr::null_mut()) };
}

struct World {
    controllers: *mut c_void,
    lamps: Lamps,
}

// SAFETY: the pointers are compared and prefetched. Only a body's is ever used to reach the object, in a walk that has
// just met that body on a live part.
unsafe impl Send for World {}

struct Walk {
    lamps: *mut Lamps,
    mode: LeverMode,
}

/// The lamps of one world, in walk order.
#[derive(Default)]
struct Lamps {
    known: Vec<Known>,
    /// Index in `known`, for a lamp that comes out of turn.
    at: HashMap<*const Lamp, u32>,
    /// Index in `known` of the lamp expected next.
    next: usize,
    bodies: Vec<Body>,
    body_at: HashMap<*const BodyObject, u32>,
    /// The number of walks so far.
    walk: u64,
    counts: Counts,
}

#[derive(Default)]
struct Counts {
    lamps: u64,
    left_out: u64,
    /// Lamps that came out of turn.
    astray: u64,
    equal: u64,
    differed: u64,
}

/// A lamp with the inputs and the result of its last stored computation.
#[repr(align(64))]
struct Known {
    lamp: *const Lamp,
    part: *const Part,
    effect: *const Effect,
    kind: *const Kind,
    cell: [i32; 9],
    middle: [u32; 3],
    answer: Answer,
    /// Its body in `Lamps::bodies`, and the version of the place used. Version 0 stands for no answer.
    body: u32,
    version: u32,
}

const _: () = assert!(size_of::<Known>() == 128);

struct Body {
    body: *const BodyObject,
    /// The walk in which the transform was last requested.
    walk: u64,
    place: BodyPlace,
    /// Raised whenever the transform changes.
    version: u32,
    moves: bool,
}

/// How many lamps ahead memory is prefetched. Skipping a lamp takes a fraction of the time a memory access does.
const AHEAD: usize = 8;

/// Points the two calls of the walk and the lamps' slots at the detours, which `_pinned` keeps loaded for good. `mode`
/// is on or check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no world runs yet, so no thread runs the calls or
/// calls through the slots while they are rewritten (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &LightPlaceSites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let walk = address(sites.walk.rva)?;
    let first_walk_call = address(sites.first_walk_call.rva)?;
    let last_walk_call = address(sites.last_walk_call.rva)?;
    let lamp = address(sites.lamp_rva)?;
    let lamp_slot = address(sites.lamp_slot_rva)?;
    let headlight_slot = address(sites.headlight_slot_rva)?;
    let body_place = address(sites.body_place.rva)?;
    // SAFETY: each address is a function discovery found by its reference body, with the type named.
    let game = unsafe {
        Game {
            walk: mem::transmute::<usize, WalkFn>(walk),
            lamp: mem::transmute::<usize, LampFn>(lamp),
            body_place: mem::transmute::<usize, BodyPlaceFn>(body_place),
        }
    };
    HOOK.set(Hook { game, mode })
        .map_err(|_| InstallError::AlreadyInstalled)?;
    let lamp_detour: LampFn = lamp_detour;
    for (slot, what) in [
        (lamp_slot, "the lamps' step"),
        (headlight_slot, "the headlights' step"),
    ] {
        // SAFETY: the caller's contract: the slots are in the exe's image, which stays mapped, and the detour has the
        // signature of the function in them.
        unsafe { slot::swap(slot as *mut usize, lamp, lamp_detour as usize) }
            .map_err(InstallError::at(what))?;
    }
    let walk_detour: WalkFn = walk_detour;
    for (site, what) in [
        (first_walk_call, "the first walk over the controllers"),
        (last_walk_call, "the last walk over the controllers"),
    ] {
        // SAFETY: the caller's contract. The detour takes the function's arguments. Until these calls are taken the other
        // detour leaves all to the game.
        unsafe { call::retarget(site as *mut u8, walk, walk_detour as usize) }
            .map_err(InstallError::at(what))?;
    }
    Ok(())
}

// # Safety
// Called where the game walks the controllers of a world, with the call's arguments.
unsafe extern "C-unwind" fn walk_detour(controllers: *mut c_void, seconds: f32) {
    // Set before the calls were pointed here.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the game's own arguments.
    let by_game = || unsafe { (hook.game.walk)(controllers, seconds) };
    let mode = speed_up::lever(hook.mode);
    if mode == LeverMode::Off {
        return by_game();
    }
    let mut worlds = match WORLDS.try_lock() {
        Ok(worlds) => worlds,
        Err(TryLockError::Poisoned(worlds)) => worlds.into_inner(),
        // Another walk is running. The game updates the lamps of this one.
        Err(TryLockError::WouldBlock) => return by_game(),
    };
    let lamps = lamps_of(&mut worlds, controllers);
    within(lamps, mode, &stats::LIGHT_PLACE, by_game);
}

// # Safety
// Called through the lamps' vtables, with the function's arguments.
unsafe extern "C-unwind" fn lamp_detour(lamp: *const Lamp, seconds: f32) {
    // Set before the slots were pointed here.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the game's own arguments, on the walking thread.
    unsafe { step(&hook.game, lamp, seconds) }
}

fn lamps_of(worlds: &mut Vec<World>, controllers: *mut c_void) -> &mut Lamps {
    let at = worlds
        .iter()
        .position(|world| world.controllers == controllers)
        .unwrap_or_else(|| {
            if worlds.len() >= WORLDS_KEPT {
                worlds.clear();
            }
            worlds.push(World {
                controllers,
                lamps: Lamps::default(),
            });
            worlds.len() - 1
        });
    &mut worlds[at].lamps
}

/// Runs `walk` with `step` working in `mode`, then adds the counts to `counters`.
fn within(lamps: &mut Lamps, mode: LeverMode, counters: &LightPlaceCounters, walk: impl FnOnce()) {
    /// Ends the walk even if the game's function unwinds.
    struct End<'a>(*mut Lamps, &'a LightPlaceCounters);
    impl Drop for End<'_> {
        fn drop(&mut self) {
            WALK.set(ptr::null_mut());
            // SAFETY: the lamps `within` borrows, which `step` can no longer reach.
            unsafe { (*self.0).end(self.1) };
        }
    }
    lamps.walk += 1;
    lamps.next = 0;
    let lamps = ptr::from_mut(lamps);
    let mut under_way = Walk { lamps, mode };
    let _end = End(lamps, counters);
    WALK.set(&mut under_way);
    walk();
}

/// Updates one lamp with the game's function, or skips it if its light has not moved.
///
/// # Safety
/// `lamp` is live, and this is the walking thread, inside `within` or outside of any.
unsafe fn step(game: &Game, lamp: *const Lamp, seconds: f32) {
    let walk = WALK.get();
    // SAFETY: the caller's contract, for the whole block. The lamps are not borrowed while the game's function runs.
    unsafe {
        if walk.is_null() {
            return (game.lamp)(lamp, seconds);
        }
        let Walk { lamps, mode } = *walk;
        let found = (*lamps).find(game, lamp);
        if let Found::Same(at) = found {
            if mode != LeverMode::Check {
                return;
            }
            (game.lamp)(lamp, seconds);
            let lamps = &mut *lamps;
            if (*(*lamp).effect).place == lamps.known[at].answer {
                lamps.counts.equal += 1;
            } else {
                lamps.counts.differed += 1;
            }
            return;
        }
        (game.lamp)(lamp, seconds);
        if let Found::Another(at, body) = found
            && took(lamp)
        {
            (*lamps).keep(at, body, lamp);
        }
    }
}

/// Whether the game's function passed a result to the effect, and the effect accepted it.
///
/// # Safety
/// `lamp` is live, with its part, the part's body and an effect.
unsafe fn took(lamp: *const Lamp) -> bool {
    // SAFETY: the caller's contract. The game's function asks the body the same through its vtable; both only read.
    unsafe {
        let Lamp {
            part,
            effect,
            fixed,
            ..
        } = &*lamp;
        let body = (**part).body;
        let shown = !fixed || ((*(*body).vtable).ready)(body) && !((*(*body).vtable).leaving)(body);
        shown && (**effect).fixed_to == -1 && (**effect).state & GONE == 0
    }
}

/// What `Lamps::find` found out about a lamp.
#[derive(Clone, Copy)]
enum Found {
    /// The effect already holds what the game would compute. Index in `Lamps::known`.
    Same(usize),
    /// The result has changed and is worth storing. Indices of the lamp and of its body.
    Another(usize, u32),
    /// The body moves, or the lamp shows nothing. There is nothing to store.
    Passing,
}

impl Lamps {
    /// Finds a lamp and compares everything its result depends on.
    ///
    /// # Safety
    /// `lamp` is live, with its part and effect.
    unsafe fn find(&mut self, game: &Game, lamp: *const Lamp) -> Found {
        self.counts.lamps += 1;
        self.fetch(self.next + AHEAD);
        let at = self.turn_of(lamp);
        // SAFETY: the caller's contract: what the game's function reads in any case.
        let (part, effect) = unsafe { (&*(*lamp).part, (*lamp).effect) };
        if effect.is_null() || part.body.is_null() {
            return Found::Passing;
        }
        let body = self.known[at].body;
        let body = match self.bodies.get(body as usize) {
            Some(kept) if kept.body == part.body => body,
            _ => self.body(part.body),
        };
        let kept = &mut self.bodies[body as usize];
        if kept.walk != self.walk {
            kept.walk = self.walk;
            let mut place = BodyPlace::default();
            // SAFETY: the body of a live part.
            unsafe { (game.body_place)(part.body, &mut place) };
            kept.moves = kept.place != place || kept.version == 0;
            if kept.moves {
                kept.place = place;
                // Skips 0, which means that no result is stored.
                kept.version = kept.version.wrapping_add(1).max(1);
            }
        }
        if kept.moves {
            return Found::Passing;
        }
        // SAFETY: a part has its kind as long as it lives.
        let middle = unsafe { (*part.kind).middle };
        let known = &self.known[at];
        let same = known.version == kept.version
            && known.body == body
            && ptr::eq(known.part, part)
            && known.effect == effect
            && known.kind == part.kind
            && known.cell == part.cell
            && known.middle == middle
            // SAFETY: the lamp's effect, checked for null.
            && known.answer == unsafe { (*effect).place };
        if same {
            self.counts.left_out += 1;
            Found::Same(at)
        } else {
            Found::Another(at, body)
        }
    }

    /// Finds a lamp's index in `known`, adding a new one, and expects the lamp after it next.
    fn turn_of(&mut self, lamp: *const Lamp) -> usize {
        if self
            .known
            .get(self.next)
            .is_some_and(|known| known.lamp == lamp)
        {
            self.next += 1;
            return self.next - 1;
        }
        self.counts.astray += 1;
        if let Some(&at) = self.at.get(&lamp) {
            self.next = at as usize + 1;
            return at as usize;
        }
        // While all are new, each comes in turn next time.
        let at = self.known.len();
        if self.next == at {
            self.next += 1;
        }
        self.at.insert(lamp, at as u32);
        self.known.push(Known {
            lamp,
            part: ptr::null(),
            effect: ptr::null(),
            kind: ptr::null(),
            cell: [0; 9],
            middle: [0; 3],
            answer: [0; 7],
            body: 0,
            version: 0,
        });
        at
    }

    /// Finds a body's index in `bodies`, adding a new one.
    fn body(&mut self, body: *const BodyObject) -> u32 {
        let bodies = &mut self.bodies;
        *self.body_at.entry(body).or_insert_with(|| {
            bodies.push(Body {
                body,
                walk: 0,
                place: [0; 16],
                version: 0,
                moves: true,
            });
            bodies.len() as u32 - 1
        })
    }

    /// Stores the result the effect accepted.
    ///
    /// # Safety
    /// `at` and `body` are what `find` returned for `lamp`, which is live, with its part and effect.
    unsafe fn keep(&mut self, at: usize, body: u32, lamp: *const Lamp) {
        // SAFETY: the caller's contract.
        unsafe {
            let part = &*(*lamp).part;
            self.known[at] = Known {
                lamp,
                part,
                effect: (*lamp).effect,
                kind: part.kind,
                cell: part.cell,
                middle: (*part.kind).middle,
                answer: (*(*lamp).effect).place,
                body,
                version: self.bodies[body as usize].version,
            };
        }
    }

    /// Prefetches what `find` and the walk read of the lamp expected at `at`.
    fn fetch(&self, at: usize) {
        let Some(known) = self.known.get(at) else {
            return;
        };
        let fetch = |object: *const c_void, offset: usize| {
            // SAFETY: a prefetch is a hint. It reads nothing and is allowed for any address, even a freed one.
            unsafe { _mm_prefetch::<_MM_HINT_T0>(object.cast::<i8>().wrapping_add(offset)) };
        };
        for offset in [0, 0x48, 0xd0, 0x150] {
            fetch(known.lamp.cast(), offset);
        }
        for offset in [0x30, 0x53, 0x80] {
            fetch(known.part.cast(), offset);
        }
        for offset in [0x44, 0x5f] {
            fetch(known.effect.cast(), offset);
        }
        fetch(known.kind.cast(), 0x30);
    }

    /// Ends a walk. If many lamps came out of turn or are gone, everything is forgotten and the next walk starts over.
    fn end(&mut self, counters: &LightPlaceCounters) {
        let counts = mem::take(&mut self.counts);
        counters.lamps.add(counts.lamps);
        counters.left_out.add(counts.left_out);
        counters.equal.add(counts.equal);
        counters.differed.add(counts.differed);
        let lamps = counts.lamps as usize;
        let all_new = self.known.len() as u64 == counts.astray;
        if (counts.astray * 8 > counts.lamps && !all_new)
            || self.known.len() > 2 * lamps + 64
            || self.bodies.len() > lamps + 64
        {
            self.known.clear();
            self.at.clear();
            self.bodies.clear();
            self.body_at.clear();
        }
    }
}
