//! Computes the water's push on every part of a creation in our own loop, with the game's arithmetic.
//!
//! Each tick the game's loop goes over the creations in every water. For each part it looks up where the creation and
//! the part are, how the part is turned and how dense it is, then computes the push and queues it as an impulse. On a
//! ship of 17 000 parts that is a dozen calls per part and as many reads of memory that is not in the cache, and most
//! of them return the same as for the part before.
//!
//! The loop looks up each creation's rigid body and skips a creation that has none. That lookup is retargeted to
//! `rigid_detour`, which reads the data the parts share once, computes the push on each part (`push`), queues the same
//! impulses in the same order with the game's own function, and returns a null body so that the loop skips the
//! creation. `water_detour` wraps the loop and clears the cached data before it runs. Within one loop the cache stays
//! valid because nothing moves: the loop clears the dry flag of the parts it pushes and queues impulses for the next
//! tick.
//!
//! The push is the game's to the last bit. Before the first use `proof` compares the three functions behind it with the
//! game's own. A creation is left to the game's loop when they differ, or when the data the lever needs is not what the
//! loop expects. The arithmetic between those calls is compared only in check mode, impulse by impulse.
//!
//! In check mode the game's loop computes and queues everything. Two more of its calls are retargeted, the push into
//! the queue and the change of a part's flags, and compared with what our loop would have done.
//!
//! Nothing here logs: each loop bumps counters in `stats`, and the log writer thread reports them.

use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
use std::cell::{Cell, RefCell};
use std::mem;
use std::ptr;
use std::sync::OnceLock;

use crate::config::LeverMode;
use crate::game::build::{BuoyancySites, Site};
use crate::game::bullet::shape::{Aligned, Matrix};
use crate::game::buoyancy::{
    self, Body, DENSE, DRY, Densities, FindWaterFn, LEAST_DENSITY, Part, PartPointer, Rigid,
    Rotation, Shape, World,
};
use crate::game::image::Image;
use crate::game::impulse::Impulse;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::call;
use crate::speed_up;
use crate::stats::{self, BuoyancyCounters};

mod check;
mod proof;
mod push;
#[cfg(test)]
mod tests;

use check::Checked;
use push::{Motion, Stuff};

/// The game's loop over one water, called with the water manager and the water's number.
type WaterFn = unsafe extern "C-unwind" fn(usize, u32);
/// Finds a creation's body by number. The result points at the game's pointer to it, which is null if there is none.
type FindBodyFn = unsafe extern "C-unwind" fn(usize, u32, bool) -> *const *const Body;
/// The same lookup for the rigid body in the physics.
type FindRigidFn = unsafe extern "C-unwind" fn(usize, u32) -> *const *const Rigid;
type FindWorldFn = unsafe extern "C-unwind" fn(usize, u16, bool) -> *const World;
/// Writes a body's world transform into the given matrix and returns that matrix.
type TransformFn = unsafe extern "C-unwind" fn(*const Body, *mut Matrix) -> *mut Matrix;
/// The same for a part's transform within its body.
type PlaceFn = unsafe extern "C-unwind" fn(*const Part, *mut Matrix) -> *mut Matrix;
/// Extracts the rotation from a matrix.
type RotationFn = unsafe extern "C-unwind" fn(*const Matrix, *mut Rotation);
/// Computes the force on a box. In order: the force to fill in; the box's position, rotation, speed, size, friction and
/// density; the depth to fill in; the height of the water's surface; whether the body never moves.
type ForceFn = unsafe extern "C-unwind" fn(
    *mut [f32; 3],
    *const [f32; 3],
    *const Rotation,
    *const [f32; 3],
    *const [f32; 3],
    f32,
    i32,
    *mut f32,
    f32,
    bool,
) -> *mut [f32; 3];
/// Copies an impulse into a queue.
type QueueFn = unsafe extern "C-unwind" fn(usize, *const Impulse);
/// Sets a part's flags.
type FlagsFn = unsafe extern "C-unwind" fn(*const Part, *const u8);

/// How many parts ahead the loop prefetches.
const PART_AHEAD: usize = 12;
/// Slots in the shape cache, a power of two.
const SHAPES: usize = 256;

/// The game's functions, and the addresses of the three globals the loop reads.
#[derive(Clone, Copy)]
struct Game {
    water: WaterFn,
    find_water: FindWaterFn,
    find_body: FindBodyFn,
    find_rigid: FindRigidFn,
    find_world: FindWorldFn,
    transform: TransformFn,
    place: PlaceFn,
    rotation: RotationFn,
    force: ForceFn,
    queue: QueueFn,
    flags: FlagsFn,
    /// Returns the phase of the tick this thread is in.
    moment: unsafe fn() -> u32,
    densities: *const *const Densities,
    worlds: *const usize,
    /// The object told about a change of a part's flags. While it is null the loop leaves the flags alone.
    listener: *const usize,
}

// SAFETY: the pointers are to globals of the loaded exe, which stays for good; they are read where the game reads them.
unsafe impl Send for Game {}
// SAFETY: as above.
unsafe impl Sync for Game {}

struct Hook {
    game: Game,
    mode: LeverMode,
}

// Set once, before any call reaches a detour.
static HOOK: OnceLock<Hook> = OnceLock::new();

/// A thread's state while it runs the game's loop.
struct Kept {
    /// Off outside the loop.
    mode: Cell<LeverMode>,
    manager: Cell<usize>,
    water: Cell<u32>,
    /// The loop's water, read when the first body needs it.
    pool: Cell<Option<Pool>>,
    shapes: RefCell<Shapes>,
    parts: Cell<u64>,
    /// Bodies left to the game's loop.
    left: Cell<u64>,
    checked: RefCell<Checked>,
}

thread_local! {
    static KEPT: Kept = const { Kept::new() };
}

/// The water one loop runs over.
#[derive(Clone, Copy)]
struct Pool {
    surface: f32,
    dense: bool,
}

/// A cache of what the parts of a shape share, by the shape's address. A shape that hashes to a taken slot replaces its
/// entry.
#[derive(Default)]
struct Shapes(Vec<(*const Shape, Stuff)>);

/// What all parts of a body share.
struct Scene<'a> {
    parts: &'a [PartPointer],
    motion: Motion,
    pool: Pool,
    fixed: bool,
    body: i32,
    queue: usize,
    listened: bool,
    densities: *const Densities,
}

/// What the loop does for one part.
struct Act {
    part: *const Part,
    impulse: Impulse,
    /// The part's new flags, set before the impulse is queued. `None` if they stay.
    flags: Option<u8>,
}

/// The null body `rigid_detour` returns to make the loop skip a creation.
struct Nobody(*const Rigid);
// SAFETY: a null pointer that nothing writes.
unsafe impl Sync for Nobody {}
static NOBODY: Nobody = Nobody(ptr::null());

impl Kept {
    const fn new() -> Self {
        Self {
            mode: Cell::new(LeverMode::Off),
            manager: Cell::new(0),
            water: Cell::new(0),
            pool: Cell::new(None),
            shapes: RefCell::new(Shapes(Vec::new())),
            parts: Cell::new(0),
            left: Cell::new(0),
            checked: RefCell::new(Checked::new()),
        }
    }

    fn flush(&self, counters: &BuoyancyCounters) {
        counters.waters.bump();
        counters.parts.add(self.parts.take());
        counters.left.add(self.left.take());
        let (equal, differed) = self.checked.borrow_mut().take_counts();
        counters.equal.add(equal);
        counters.differed.add(differed);
    }
}

/// Retargets the tick's call of the loop and the loop's rigid-body lookup to the detours, which `_pinned` keeps loaded
/// for good. Check mode retargets two more of the loop's calls. `mode` is on or check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no world runs yet, so no thread runs the calls while
/// they are rewritten (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &BuoyancySites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let at = |rva: u32| image.place(rva).ok_or(InstallError::OutsideImage);
    let place = |site: &Site| at(site.rva);
    let read = |site: &Site| at(site.qword_read_target().ok_or(InstallError::OutsideImage)?);
    // SAFETY: discovery matched the whole body of each function, and with it the arguments it takes.
    let game = unsafe {
        Game {
            water: mem::transmute::<usize, WaterFn>(place(&sites.water)?),
            find_water: mem::transmute::<usize, FindWaterFn>(at(sites.find_water_rva)?),
            find_body: mem::transmute::<usize, FindBodyFn>(at(sites.find_body_rva)?),
            find_rigid: mem::transmute::<usize, FindRigidFn>(at(sites.find_rigid_rva)?),
            find_world: mem::transmute::<usize, FindWorldFn>(at(sites.find_world_rva)?),
            transform: mem::transmute::<usize, TransformFn>(place(&sites.transform)?),
            place: mem::transmute::<usize, PlaceFn>(place(&sites.place)?),
            rotation: mem::transmute::<usize, RotationFn>(place(&sites.rotation)?),
            force: mem::transmute::<usize, ForceFn>(at(sites.force_rva)?),
            queue: mem::transmute::<usize, QueueFn>(at(sites.queue_rva)?),
            flags: mem::transmute::<usize, FlagsFn>(at(sites.flags_rva)?),
            moment: buoyancy::moment,
            densities: read(&sites.densities_read)? as *const *const Densities,
            worlds: read(&sites.worlds_read)? as *const usize,
            listener: read(&sites.listener_read)? as *const usize,
        }
    };
    HOOK.set(Hook { game, mode })
        .map_err(|_| InstallError::AlreadyInstalled)?;
    let detours = [
        (
            "the water's push into a queue",
            &sites.queue_call,
            sites.queue_rva,
            queue_detour as QueueFn as usize,
        ),
        (
            "the water's change of a part's flags",
            &sites.flags_call,
            sites.flags_rva,
            flags_detour as FlagsFn as usize,
        ),
        (
            "the water's lookup of a rigid body",
            &sites.find_rigid_call,
            sites.find_rigid_rva,
            rigid_detour as FindRigidFn as usize,
        ),
        // The call of the loop goes last. Until it is retargeted the other detours pass every call on to the game.
        (
            "the water's loop",
            &sites.water_call,
            sites.water.rva,
            water_detour as WaterFn as usize,
        ),
    ];
    let wanted = if mode == LeverMode::Check { 0 } else { 2 };
    for &(what, site, function, detour) in &detours[wanted..] {
        // SAFETY: the caller's contract. Each detour has the signature of the function it replaces.
        unsafe { call::retarget(place(site)? as *mut u8, at(function)?, detour) }
            .map_err(InstallError::at(what))?;
    }
    Ok(())
}

fn hook() -> &'static Hook {
    // Set before the calls were retargeted.
    HOOK.get().unwrap_or_else(|| std::process::abort())
}

// # Safety
// This detour and those below are called from the game's call sites, with the arguments of the function each replaces.
unsafe extern "C-unwind" fn water_detour(manager: usize, water: u32) {
    let hook = hook();
    // SAFETY: the game's own arguments.
    unsafe {
        go_through(
            &hook.game,
            speed_up::lever(hook.mode),
            &stats::BUOYANCY,
            manager,
            water,
        );
    }
}

unsafe extern "C-unwind" fn rigid_detour(bodies: usize, id: u32) -> *const *const Rigid {
    let game = &hook().game;
    // SAFETY: as above.
    KEPT.with(|kept| unsafe { rigid(game, kept, proof::holds(game), bodies, id) })
}

unsafe extern "C-unwind" fn queue_detour(queue: usize, impulse: *const Impulse) {
    // SAFETY: as above.
    KEPT.with(|kept| unsafe { queued(&hook().game, kept, queue, impulse) });
}

unsafe extern "C-unwind" fn flags_detour(part: *const Part, flags: *const u8) {
    // SAFETY: as above.
    KEPT.with(|kept| unsafe { flagged(&hook().game, kept, part, flags) });
}

/// Runs the game's loop over one water with fresh per-thread state, then adds up what it counted.
///
/// # Safety
/// `manager` and `water` are the arguments the game calls its loop with, and `game` holds its functions.
unsafe fn go_through(
    game: &Game,
    mode: LeverMode,
    counters: &BuoyancyCounters,
    manager: usize,
    water: u32,
) {
    KEPT.with(|kept| {
        kept.mode.set(mode);
        kept.manager.set(manager);
        kept.water.set(water);
        kept.pool.set(None);
        kept.shapes.borrow_mut().0.clear();
    });
    // SAFETY: the caller's contract.
    unsafe { (game.water)(manager, water) };
    KEPT.with(|kept| {
        kept.mode.set(LeverMode::Off);
        if mode != LeverMode::Off {
            kept.checked.borrow_mut().body_ends();
            kept.flush(counters);
        }
    });
}

/// Answers the loop's lookup of the rigid body `id`. On the way it handles the creation's parts, or in check mode notes
/// what it would do with them. `proven` tells whether our push matches the game's.
///
/// # Safety
/// `bodies` and `id` are the loop's arguments for the lookup, and `game` holds the game's functions.
unsafe fn rigid(
    game: &Game,
    kept: &Kept,
    proven: bool,
    bodies: usize,
    id: u32,
) -> *const *const Rigid {
    // SAFETY: the caller's contract.
    let found = unsafe { (game.find_rigid)(bodies, id) };
    let mode = kept.mode.get();
    // SAFETY: the lookup returns a pointer to one of the game's pointers, or to a null one.
    if mode == LeverMode::Off || unsafe { *found }.is_null() {
        return found;
    }
    kept.checked.borrow_mut().body_ends();
    // SAFETY: as above; the loop has found the body before it looks up the rigid body.
    let scene = proven
        .then(|| unsafe { self::scene(game, kept, *(game.find_body)(bodies, id, false), &**found) })
        .flatten();
    let Some(scene) = scene else {
        kept.left.set(kept.left.get() + 1);
        return found;
    };
    kept.parts.set(kept.parts.get() + scene.parts.len() as u64);
    // Taken out, so that nothing is borrowed while the game's code runs.
    let mut shapes = kept.shapes.take();
    if mode == LeverMode::Check {
        let mut checked = kept.checked.borrow_mut();
        checked.body_starts(scene.queue);
        // SAFETY: the scene belongs to a live body, and nothing changes its parts meanwhile.
        unsafe { each(&scene, &mut shapes, |act| checked.expect(act)) };
        kept.shapes.replace(shapes);
        return found;
    }
    // SAFETY: as above. The queue is the one the loop would have used.
    unsafe {
        each(&scene, &mut shapes, |act| {
            if let Some(flags) = act.flags {
                (game.flags)(act.part, &raw const flags);
            }
            (game.queue)(scene.queue, &raw const act.impulse);
        });
    }
    kept.shapes.replace(shapes);
    &raw const NOBODY.0
}

/// The game's push into a queue. Check mode compares it with ours first.
///
/// # Safety
/// `queue` and `impulse` are the game's, and `game` holds its functions.
unsafe fn queued(game: &Game, kept: &Kept, queue: usize, impulse: *const Impulse) {
    if kept.mode.get() == LeverMode::Check {
        // SAFETY: the loop's own live impulse.
        let impulse = unsafe { &*impulse };
        kept.checked.borrow_mut().queued(queue, impulse);
    }
    // SAFETY: the caller's contract.
    unsafe { (game.queue)(queue, impulse) };
}

/// The game's change of a part's flags, compared the same way.
///
/// # Safety
/// As for `queued`, with a part and its new flags.
unsafe fn flagged(game: &Game, kept: &Kept, part: *const Part, flags: *const u8) {
    if kept.mode.get() == LeverMode::Check {
        // SAFETY: the loop's own flags.
        let flags = unsafe { *flags };
        kept.checked.borrow_mut().flagged(part, flags);
    }
    // SAFETY: the caller's contract.
    unsafe { (game.flags)(part, flags) };
}

/// Reads what the parts of `body` share. `None` leaves the body to the game's loop.
///
/// # Safety
/// `body` is null or live, as is `rigid`, and `game` holds the game's functions.
unsafe fn scene<'a>(
    game: &Game,
    kept: &Kept,
    body: *const Body,
    rigid: &Rigid,
) -> Option<Scene<'a>> {
    // SAFETY: the caller's contract. The world is looked up the way the loop does it, and its physics is null or live.
    unsafe {
        let live = body.as_ref()?;
        let pool = match kept.pool.get() {
            Some(pool) => pool,
            None => pool(game, kept)?,
        };
        let world = (game.find_world)(*game.worlds, live.world, true).as_ref()?;
        if world.physics == 0 {
            return None;
        }
        let queue = world.physics + buoyancy::queue_for((game.moment)())?;
        let mut transform = [[0.0; 4]; 4];
        (game.transform)(body, &mut transform);
        let len = (live.parts_end as usize).saturating_sub(live.parts as usize)
            / size_of::<PartPointer>();
        let parts = if len == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(live.parts, len)
        };
        Some(Scene {
            parts,
            motion: Motion {
                transform,
                origin: (*rigid.place).origin,
                velocity: rigid.velocity,
                spin: rigid.spin,
            },
            pool,
            fixed: ((*live.table).fixed)(body),
            body: live.id,
            queue,
            listened: *game.listener != 0,
            densities: *game.densities,
        })
    }
}

/// The surface height and the density class of this loop's water, cached for its next bodies.
///
/// # Safety
/// `game` holds the game's functions and `kept` the running loop's arguments.
unsafe fn pool(game: &Game, kept: &Kept) -> Option<Pool> {
    // SAFETY: the loop found the same water. Its ghost and the ghost's shape are live, and the matrix and both bounds
    // have the alignment of Bullet's own.
    let pool = unsafe {
        let water = (game.find_water)(kept.manager.get(), kept.water.get(), false).as_ref()?;
        let ghost = &*water.ghost;
        let at = Aligned(ghost.transform);
        let (mut least, mut most) = (Aligned([0.0; 4]), Aligned([0.0; 4]));
        ((*(*ghost.shape).table).bounds)(ghost.shape, &at, &mut least, &mut most);
        Pool {
            surface: most.0[2],
            dense: water.kind == DENSE,
        }
    };
    kept.pool.set(Some(pool));
    Some(pool)
}

/// Computes the push on each part of the scene and passes those the game would queue to `act`, in the game's order.
///
/// # Safety
/// The scene's parts are live, and nothing else changes them meanwhile.
#[inline]
unsafe fn each(scene: &Scene, shapes: &mut Shapes, mut act: impl FnMut(&Act)) {
    let parts = scene.parts;
    for next in parts.iter().take(PART_AHEAD) {
        fetch(next.part);
    }
    for (turn, pointer) in parts.iter().enumerate() {
        if let Some(next) = parts.get(turn + PART_AHEAD) {
            fetch(next.part);
        }
        // SAFETY: the caller's contract. A part's shape is null or live.
        unsafe {
            let part = &*pointer.part;
            if part.shape.is_null() {
                continue;
            }
            let stuff = shapes.of(part.shape, scene.pool.dense, scene.densities);
            let place = push::place(&part.place, &stuff.centre);
            let push = push::push(
                &scene.motion,
                &place,
                stuff,
                scene.pool.surface,
                scene.fixed,
            );
            if !push::counts(&push.force) {
                continue;
            }
            let wet = scene.listened && push.depth >= f32::EPSILON && part.flags & DRY != 0;
            let four = |[x, y, z]: [f32; 3]| Aligned([x, y, z, 0.0]);
            act(&Act {
                part: pointer.part,
                impulse: Impulse {
                    body: scene.body,
                    force: four(push.force),
                    arm: four(push.arm),
                    place,
                    flag: 1,
                },
                flags: wet.then_some(part.flags & !DRY),
            });
        }
    }
}

impl Shapes {
    /// What the push needs to know about `shape`, from the cache if it is there.
    ///
    /// # Safety
    /// `shape` is live, and `densities` is null or the game's live map.
    unsafe fn of(
        &mut self,
        shape: *const Shape,
        dense: bool,
        densities: *const Densities,
    ) -> &Stuff {
        if self.0.is_empty() {
            self.0.resize(SHAPES, (ptr::null(), Stuff::default()));
        }
        let address = shape as usize;
        let slot = &mut self.0[(address >> 4 ^ address >> 12) % SHAPES];
        if slot.0 != shape {
            // SAFETY: the caller's contract.
            let (shape, density) = unsafe {
                let shape = &*shape;
                let density = densities.as_ref().map_or(0, |map| map.of(&shape.kind));
                (shape, density)
            };
            let density = if dense {
                density.max(LEAST_DENSITY)
            } else {
                density
            };
            let stuff = Stuff {
                friction: shape.friction,
                density: density as f32,
                size: shape.size.map(|blocks| blocks as f32),
                centre: shape.centre,
            };
            *slot = (shape, stuff);
        }
        &slot.1
    }
}

// Prefetches the fields the loop reads of a part. For an address that is not mapped this does nothing.
fn fetch(part: *const Part) {
    for offset in [
        mem::offset_of!(Part, place),
        mem::offset_of!(Part, shape),
        mem::offset_of!(Part, flags),
    ] {
        // SAFETY: a prefetch may be given any address.
        unsafe { _mm_prefetch::<_MM_HINT_T0>(part.wrapping_byte_add(offset).cast()) };
    }
}
