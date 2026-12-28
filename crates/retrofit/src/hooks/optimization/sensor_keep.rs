//! Reuses a sensor's last result while nothing near it has changed.
//!
//! Every tick each sensor sweeps a small box through the world along its range. Finding the bodies along the way is
//! cheap; colliding the box with their parts is not. On a machine full of sensors at rest the result is the same tick
//! after tick.
//!
//! The lever takes over the sensor's call of the sweep. It first runs the game's sweep with a callback that records
//! each body along the way and rejects it, so that nothing is collided. If the sweep line, the bodies, their order,
//! their shapes and every bit of their transforms are the same as last time, the last result is returned. Otherwise the
//! full sweep runs and its result is kept. What the game derives from the result, such as the colour of the part that
//! was hit, it still derives every time.
//!
//! A body is identified by its broadphase proxy, whose number the world never uses twice. A creation's shape has a
//! revision that counts every part added or removed. The body can also be given another shape, and the pointer does not
//! always show that: after an edit the game may allocate the new shape at the old address. So the lever also hooks the
//! function that sets a body's shape, and every call of it, for any body, drops all kept results.
//!
//! Rigid bodies and plain collision objects, the kind used for things that never move, are handled if their shape is a
//! compound, as a creation's is. A look that meets anything else is left to the game.
//!
//! In check mode the game always sweeps, and its result is compared with the one that would have been reused.
//!
//! Nothing here logs: each look bumps counters in `stats`, and the log writer thread reports them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::config::LeverMode;
use crate::game::build::SensorKeepSites;
use crate::game::bullet::compound::CompoundShape;
use crate::game::bullet::shape::{COMPOUND, CollisionShape, Matrix};
use crate::game::bullet::sweep::{
    Callback, CallbackVtable, Proxy, SensorCallback, SetShapeFn, SweepFn, SweptObject,
};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::{call, slot};
use crate::speed_up;
use crate::stats::{self, SensorKeepCounters};

#[cfg(test)]
mod tests;

/// The most sensors remembered on a thread. Entries of removed sensors are never looked up again, so at this number all
/// are dropped, and each remaining sensor sweeps once more.
const MOST: usize = 8192;

struct Hook {
    sweep: SweepFn,
    set_shape: SetShapeFn,
    body_vtables: [usize; 2],
    mode: LeverMode,
}

// Set once, before a call reaches a detour.
static HOOK: OnceLock<Hook> = OnceLock::new();

/// How many times any body was given a shape.
static SHAPES_GIVEN: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static MEMORY: RefCell<Memory> = RefCell::default();
}

#[derive(Default)]
struct Memory {
    /// Keyed by the sensor's body and its part's index in that body.
    looks: HashMap<(*const SweptObject, i32), Look>,
    /// `SHAPES_GIVEN` at the time the looks were kept.
    shapes_given: u64,
    /// The current look's bodies. Kept here to reuse the allocation.
    bodies: Vec<Body>,
}

struct Look {
    line: Line,
    bodies: Vec<Body>,
    answer: Answer,
}

type Bits = [[u32; 4]; 4];

/// The line a sensor sweeps along.
#[derive(PartialEq, Clone, Copy)]
struct Line {
    world: *const c_void,
    from: Bits,
    to: Bits,
}

/// A body on the way: everything about it that can change the sweep's result.
#[derive(PartialEq)]
struct Body {
    object: *const SweptObject,
    proxy: i32,
    shape: *const CollisionShape,
    shape_revision: i32,
    user_pointer: *const c_void,
    transform: Bits,
}

/// What the sweep writes into the callback.
#[derive(Clone, Copy)]
struct Answer {
    fraction: f32,
    normal: [f32; 4],
    point: [f32; 4],
    hit: *const SweptObject,
    hit_shape: i32,
}

impl Answer {
    fn of(callback: &SensorCallback) -> Self {
        Self {
            fraction: callback.base.fraction,
            normal: callback.normal,
            point: callback.point,
            hit: callback.hit,
            hit_shape: callback.hit_shape,
        }
    }

    fn give(&self, callback: &mut SensorCallback) {
        callback.base.fraction = self.fraction;
        callback.normal = self.normal;
        callback.point = self.point;
        callback.hit = self.hit;
        callback.hit_shape = self.hit_shape;
    }

    /// Without a hit the sweep writes only the fraction, and the game reads no more than that.
    fn is(&self, other: &Self) -> bool {
        let bits = |vector: [f32; 4]| vector.map(f32::to_bits);
        self.fraction.to_bits() == other.fraction.to_bits()
            && (self.fraction >= 1.0
                || bits(self.normal) == bits(other.normal)
                    && bits(self.point) == bits(other.point)
                    && self.hit == other.hit
                    && self.hit_shape == other.hit_shape)
    }
}

/// Retargets the sensor's call of the sweep, and the bodies' vtable slots for setCollisionShape, to the detours, which
/// `_pinned` keeps loaded for good. `mode` is on or check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no world runs yet, so no thread runs the call or
/// calls through the slots while they are rewritten (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &SensorKeepSites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let place = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let function = place(sites.sweep.rva)?;
    let site = place(sites.sweep_call.rva)?;
    // SAFETY: discovery matched the function's whole body, and with it the arguments it takes.
    let sweep = unsafe { mem::transmute::<usize, SweepFn>(function) };
    let game_set_shape = place(sites.set_shape_rva)?;
    let [rigid, object] = &sites.bodies;
    // SAFETY: as above.
    let set_shape = unsafe { mem::transmute::<usize, SetShapeFn>(game_set_shape) };
    let hook = Hook {
        sweep,
        set_shape,
        body_vtables: [place(rigid.rva)?, place(object.rva)?],
        mode,
    };
    HOOK.set(hook).map_err(|_| InstallError::AlreadyInstalled)?;
    // Before the sweep's call, so that no result is kept while shape changes go uncounted.
    let count: SetShapeFn = shape_given;
    for body in &sites.bodies {
        let slot = place(body.set_shape_slot_rva)?;
        // SAFETY: the caller's contract: the slot is in the exe's image, which stays mapped, and the detour has the
        // signature of the function in it.
        unsafe { slot::swap(slot as *mut usize, game_set_shape, count as usize) }
            .map_err(InstallError::at("a body's shape slot"))?;
    }
    let detour: SweepFn = detour;
    // SAFETY: the caller's contract. The detour has the signature of the function it replaces.
    unsafe { call::retarget(site as *mut u8, function, detour as usize) }
        .map_err(InstallError::at("the sensor's look"))
}

// # Safety
// Called through a body's vtable in place of setCollisionShape, with its arguments.
unsafe extern "C-unwind" fn shape_given(object: *mut SweptObject, shape: *const CollisionShape) {
    // Set before the slot was pointed here.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the game's own arguments.
    unsafe { give_shape(hook.set_shape, object, shape) };
}

/// Gives a body a shape and counts it. The count runs with the lever off too, since results kept earlier have to be
/// dropped. It goes up after the game's function, so a look that sees the new count also sees the new shape.
///
/// # Safety
/// `set_shape` is the game's function, called with the game's arguments.
unsafe fn give_shape(
    set_shape: SetShapeFn,
    object: *mut SweptObject,
    shape: *const CollisionShape,
) {
    // SAFETY: the caller's contract.
    unsafe { set_shape(object, shape) };
    stats::SENSOR_KEEP.shapes.bump();
    SHAPES_GIVEN.fetch_add(1, Ordering::Release);
}

// # Safety
// Called where the sensor's look calls convexSweepTest, with its arguments.
unsafe extern "C-unwind" fn detour(
    world: *const c_void,
    shape: *const c_void,
    from: *const Matrix,
    to: *const Matrix,
    callback: *mut Callback,
    penetration: f32,
) {
    // Set before the call was retargeted.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    let sweep = Sweep {
        game: hook.sweep,
        body_vtables: hook.body_vtables,
        shapes_given: SHAPES_GIVEN.load(Ordering::Acquire),
        world,
        shape,
        from,
        to,
        penetration,
    };
    // SAFETY: the game's own arguments. The one call pointed here passes a SensorCallback, which starts with the
    // callback the sweep takes.
    unsafe {
        look(
            &sweep,
            speed_up::lever(hook.mode),
            &stats::SENSOR_KEEP,
            callback.cast(),
        );
    }
}

/// One call of the sweep without its callback, and what is needed to recognise bodies and their shapes. The swept box
/// is not compared: discovery matched the code of the sensor's look, which builds the same box every time.
struct Sweep {
    game: SweepFn,
    body_vtables: [usize; 2],
    shapes_given: u64,
    world: *const c_void,
    shape: *const c_void,
    from: *const Matrix,
    to: *const Matrix,
    penetration: f32,
}

impl Sweep {
    /// # Safety
    /// The arguments are the game's, `callback` is a live sweep callback, and the world does not change during the
    /// call.
    unsafe fn run(&self, callback: *mut Callback) {
        // SAFETY: the caller's contract.
        unsafe {
            (self.game)(
                self.world,
                self.shape,
                self.from,
                self.to,
                callback,
                self.penetration,
            );
        }
    }
}

/// Fills `callback` with what the sweep finds.
///
/// # Safety
/// As for [`Sweep::run`], with the sensor's own callback as the game set it up for this look.
unsafe fn look(
    sweep: &Sweep,
    mode: LeverMode,
    counters: &SensorKeepCounters,
    callback: *mut SensorCallback,
) {
    if mode == LeverMode::Off {
        // SAFETY: the caller's contract.
        return unsafe { sweep.run(callback.cast()) };
    }
    counters.looks.bump();
    // Taken out of `MEMORY`, so that nothing is borrowed while the game's code runs.
    let mut bodies = MEMORY.with_borrow_mut(|memory| memory.at(sweep.shapes_given));
    bodies.clear();
    // SAFETY: the caller's contract.
    let known = unsafe { bodies_on_the_way(sweep, callback, &mut bodies) };
    if !known {
        counters.others.bump();
        MEMORY.with_borrow_mut(|memory| memory.bodies = bodies);
        // SAFETY: the caller's contract.
        return unsafe { sweep.run(callback.cast()) };
    }
    // SAFETY: the caller's contract; the matrices and the callback are the game's locals.
    let (line, sensor) = unsafe {
        let line = Line {
            world: sweep.world,
            from: bits(&*sweep.from),
            to: bits(&*sweep.to),
        };
        (line, ((*callback).own_object, (*callback).own_shape))
    };
    let kept = MEMORY.with_borrow(|memory| {
        memory
            .looks
            .get(&sensor)
            .filter(|look| look.line == line && look.bodies == bodies)
            .map(|look| look.answer)
    });
    if let Some(answer) = kept {
        counters.kept.bump();
        MEMORY.with_borrow_mut(|memory| memory.bodies = bodies);
        if mode == LeverMode::On {
            // SAFETY: the callback is the game's local variable, and nothing else refers to it.
            return answer.give(unsafe { &mut *callback });
        }
        // SAFETY: the caller's contract.
        let game = unsafe {
            sweep.run(callback.cast());
            Answer::of(&*callback)
        };
        if answer.is(&game) {
            counters.equal.bump();
        } else {
            counters.differed.bump();
        }
        return;
    }
    // SAFETY: the caller's contract.
    let answer = unsafe {
        sweep.run(callback.cast());
        Answer::of(&*callback)
    };
    MEMORY.with_borrow_mut(|memory| memory.keep(sensor, line, bodies, answer));
}

impl Memory {
    /// Returns the buffer for a look's bodies. Drops every kept result first if any body was given a shape since.
    fn at(&mut self, shapes_given: u64) -> Vec<Body> {
        if self.shapes_given != shapes_given {
            self.looks.clear();
            self.shapes_given = shapes_given;
        }
        mem::take(&mut self.bodies)
    }

    fn keep(
        &mut self,
        sensor: (*const SweptObject, i32),
        line: Line,
        bodies: Vec<Body>,
        answer: Answer,
    ) {
        if self.looks.len() >= MOST && !self.looks.contains_key(&sensor) {
            self.looks.clear();
        }
        let look = Look {
            line,
            bodies,
            answer,
        };
        if let Some(before) = self.looks.insert(sensor, look) {
            self.bodies = before.bodies;
        }
    }
}

/// Writes the bodies the game would collide the swept box with into `bodies`, in the game's order. Returns false if one
/// of them is of another kind or has a shape that is not a compound.
///
/// # Safety
/// As for [`look`].
unsafe fn bodies_on_the_way(
    sweep: &Sweep,
    callback: *const SensorCallback,
    bodies: &mut Vec<Body>,
) -> bool {
    // SAFETY: the caller's contract.
    let base = unsafe { &(*callback).base };
    let mut list = List {
        base: Callback {
            vtable: &LIST_VTABLE,
            fraction: base.fraction,
            group: base.group,
            mask: base.mask,
        },
        game: base,
        body_vtables: sweep.body_vtables,
        bodies,
        known: true,
    };
    // SAFETY: the caller's contract. `List` starts with the callback the sweep takes. It rejects every body, so the
    // sweep calls only its second slot.
    unsafe { sweep.run((&raw mut list).cast()) };
    list.known
}

/// A callback that records the bodies the sensor's own callback accepts and rejects all of them itself.
#[repr(C)]
struct List {
    base: Callback,
    game: *const Callback,
    body_vtables: [usize; 2],
    bodies: *mut Vec<Body>,
    known: bool,
}

static LIST_VTABLE: CallbackVtable = CallbackVtable {
    destroy: 0,
    needs_collision: write_down,
    add_result: 0,
};

// # Safety
// Called by the sweep with the `List` it was given and a proxy of its world.
unsafe extern "C-unwind" fn write_down(list: *const Callback, proxy: *const Proxy) -> bool {
    // SAFETY: the sweep passes on the pointer to the whole `List`, which only `bodies_on_the_way` holds. The game's
    // callback outlives the sweep, and every proxy in the world has a live object with a shape.
    unsafe {
        let list = list.cast_mut().cast::<List>();
        let game = (*list).game;
        if ((*(*game).vtable).needs_collision)(game, proxy) {
            let object = (*proxy).object;
            let shape = (*object).shape;
            if (*list).body_vtables.contains(&(*object).vtable) && (*shape).kind == COMPOUND {
                (*(*list).bodies).push(Body {
                    object,
                    proxy: (*proxy).id,
                    shape,
                    shape_revision: (*shape.cast::<CompoundShape>()).revision,
                    user_pointer: (*object).user_pointer,
                    transform: bits(&(*object).transform),
                });
            } else {
                (*list).known = false;
            }
        }
    }
    false
}

fn bits(matrix: &Matrix) -> Bits {
    matrix.map(|row| row.map(f32::to_bits))
}
