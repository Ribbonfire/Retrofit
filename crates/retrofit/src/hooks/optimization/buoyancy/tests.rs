use std::cell::RefCell;

use super::*;
use crate::game::bullet::shape::{BOX, CollisionShape, ShapeTable};
use crate::game::bullet::sweep::SweptObject;
use crate::game::buoyancy::{BodyTable, RigidPlace, Water};

/// One call that reached the model of the game, with its floats as bits.
#[derive(Clone, Debug, PartialEq)]
enum Done {
    Flags(usize, u8),
    Queued(usize, Vec<u32>),
}

/// What the model runs on. A body's number is its index in `bodies`.
#[derive(Clone, Copy)]
struct Setup {
    bodies: *const Creation,
    len: usize,
    world: *const World,
    water: *const Water,
    listener: usize,
    moment: u32,
    /// An error added to the model's own upward push.
    off_by: f32,
}

struct Creation {
    body: Box<Body>,
    body_at: *const Body,
    rigid_at: *const Rigid,
    _rigid: Box<Rigid>,
    _place: Box<RigidPlace>,
    parts: Vec<Part>,
    _pointers: Vec<PartPointer>,
}

thread_local! {
    static SETUP: Cell<Option<Setup>> = const { Cell::new(None) };
    static DONE: RefCell<Vec<Done>> = const { RefCell::new(Vec::new()) };
}

fn setup() -> Setup {
    SETUP.get().expect("a test sets the model up")
}

fn creation(id: u32) -> &'static Creation {
    let setup = setup();
    assert!((id as usize) < setup.len);
    // SAFETY: the test's bodies, which outlive the run.
    unsafe { &*setup.bodies.add(id as usize) }
}

unsafe extern "C-unwind" fn model_find_water(_: usize, _: u32, _: bool) -> *const Water {
    setup().water
}

unsafe extern "C-unwind" fn model_find_body(_: usize, id: u32, _: bool) -> *const *const Body {
    &raw const creation(id).body_at
}

unsafe extern "C-unwind" fn model_find_rigid(_: usize, id: u32) -> *const *const Rigid {
    &raw const creation(id).rigid_at
}

unsafe extern "C-unwind" fn model_find_world(_: usize, _: u16, _: bool) -> *const World {
    setup().world
}

unsafe extern "C-unwind" fn model_transform(_: *const Body, to: *mut Matrix) -> *mut Matrix {
    // SAFETY: the caller's room for a matrix.
    unsafe {
        *to = [
            [0.8, -0.6, 0.0, 0.0],
            [0.6, 0.8, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [10.0, -4.0, 0.25, 1.0],
        ];
    }
    to
}

unsafe extern "C-unwind" fn model_place(part: *const Part, to: *mut Matrix) -> *mut Matrix {
    // SAFETY: a live part with a shape, and room for a matrix.
    unsafe { *to = push::place(&(*part).place, &(*(*part).shape).centre) };
    to
}

unsafe extern "C-unwind" fn model_rotation(of: *const Matrix, to: *mut Rotation) {
    // SAFETY: a matrix and room for a rotation.
    unsafe { *to = push::rotation(&*of) };
}

unsafe extern "C-unwind" fn model_force(
    to: *mut [f32; 3],
    at: *const [f32; 3],
    rotation: *const Rotation,
    speed: *const [f32; 3],
    size: *const [f32; 3],
    friction: f32,
    density: i32,
    depth: *mut f32,
    surface: f32,
    fixed: bool,
) -> *mut [f32; 3] {
    // SAFETY: the caller's vectors, and room for the force and the depth.
    unsafe {
        let stuff = Stuff {
            friction,
            density: density as f32,
            size: *size,
            centre: [0.0; 3],
        };
        (*to, *depth) = push::force(&*at, &*rotation, &*speed, &stuff, surface, fixed);
        (*to)[2] += setup().off_by;
    }
    to
}

unsafe extern "C-unwind" fn model_queue(queue: usize, impulse: *const Impulse) {
    // SAFETY: a live impulse.
    let of = unsafe { &*impulse };
    let vectors = [
        [of.force.0, of.arm.0],
        [of.place[0], of.place[1]],
        [of.place[2], of.place[3]],
    ];
    let mut bits: Vec<u32> = vectors
        .as_flattened()
        .as_flattened()
        .iter()
        .map(|n| n.to_bits())
        .collect();
    bits.extend([of.body as u32, u32::from(of.flag)]);
    DONE.with_borrow_mut(|done| done.push(Done::Queued(queue, bits)));
}

unsafe extern "C-unwind" fn model_flags(part: *const Part, flags: *const u8) {
    // SAFETY: a live part and its flags.
    DONE.with_borrow_mut(|done| done.push(Done::Flags(part as usize, unsafe { *flags })));
}

unsafe extern "C-unwind" fn model_bounds(
    _: *const CollisionShape,
    at: *const Aligned<Matrix>,
    least: *mut Aligned<[f32; 4]>,
    most: *mut Aligned<[f32; 4]>,
) {
    // SAFETY: the caller's matrix, and room for both bounds.
    unsafe {
        let [x, y, z, w] = (*at).0[3];
        *least = Aligned([x - 50.0, y - 50.0, z - 9.0, w]);
        *most = Aligned([x + 50.0, y + 50.0, z, w]);
    }
}

unsafe extern "C-unwind" fn never_fixed(_: *const Body) -> bool {
    false
}

unsafe extern "C-unwind" fn always_fixed(_: *const Body) -> bool {
    true
}

fn model_moment() -> u32 {
    setup().moment
}

// The game's loop as the lever sees it: the rigid-body lookup for each body, then the game's arithmetic for each part
// of a body that has one.
unsafe extern "C-unwind" fn model_water(_: usize, _: u32) {
    let game = game();
    KEPT.with(|kept| {
        for id in 0..setup().len as u32 {
            // SAFETY: the test's live bodies.
            unsafe {
                let proven = proof::compared(&game);
                let found = *rigid(&game, kept, proven, 0, id);
                if !found.is_null() {
                    the_games_parts(&game, kept, creation(id));
                }
            }
        }
    });
}

// # Safety
// The test's live bodies.
unsafe fn the_games_parts(game: &Game, kept: &Kept, creation: &Creation) {
    // SAFETY: the caller's contract.
    unsafe {
        let model = Setup {
            off_by: 0.0,
            ..setup()
        };
        let mut scene = {
            let off_by = setup().off_by;
            SETUP.set(Some(model));
            let inner = Kept::new();
            let scene = super::scene(game, &inner, creation.body_at, &*creation.rigid_at);
            SETUP.set(Some(Setup { off_by, ..model }));
            let Some(scene) = scene else { return };
            scene
        };
        scene.listened = model.listener != 0;
        // Part by part, the flags before the push, as in the game's loop. The push is computed with the lever's own
        // code, which the tests of `push` and the proof against the game's functions cover.
        for pointer in scene.parts {
            let part = &*pointer.part;
            let Some(shape) = part.shape.as_ref() else {
                continue;
            };
            let place = push::place(&part.place, &shape.centre);
            let stuff = *Shapes::default().of(shape, scene.pool.dense, scene.densities);
            let push = push::push(
                &scene.motion,
                &place,
                &stuff,
                scene.pool.surface,
                scene.fixed,
            );
            let [x, y, z] = push.force;
            if x * x + y * y + z * z < f32::EPSILON * f32::EPSILON {
                continue;
            }
            if scene.listened && push.depth >= f32::EPSILON && part.flags & 2 != 0 {
                flagged(game, kept, part, &(part.flags & !2));
            }
            let impulse = Impulse {
                body: scene.body,
                force: Aligned([x, y, z + setup().off_by, 0.0]),
                arm: Aligned([push.arm[0], push.arm[1], push.arm[2], 0.0]),
                place,
                flag: 1,
            };
            queued(game, kept, scene.queue, &raw const impulse);
        }
    }
}

fn game() -> Game {
    static NONE: usize = 0;
    let listener = SETUP.with(|setup| setup.as_ptr());
    // SAFETY: the cell holds a setup for the whole test, and nothing moves it.
    let listener = unsafe {
        (*listener)
            .as_ref()
            .map_or(&raw const NONE, |s| &raw const s.listener)
    };
    Game {
        water: model_water,
        find_water: model_find_water,
        find_body: model_find_body,
        find_rigid: model_find_rigid,
        find_world: model_find_world,
        transform: model_transform,
        place: model_place,
        rotation: model_rotation,
        force: model_force,
        queue: model_queue,
        flags: model_flags,
        moment: model_moment,
        densities: (&raw const NONE).cast(),
        worlds: &raw const NONE,
        listener,
    }
}

fn zeroed<T>() -> T {
    // SAFETY: only used for the game's structs of numbers and raw pointers, which may be all zero bytes.
    unsafe { mem::MaybeUninit::zeroed().assume_init() }
}

static MOVING: BodyTable = BodyTable::of(never_fixed);
static FIXED: BodyTable = BodyTable::of(always_fixed);

/// A creation whose parts rise in a diagonal line through the surface. Every third one has no shape.
fn made(id: i32, parts: i32, table: &'static BodyTable, shapes: &[Shape; 2]) -> Creation {
    let parts: Vec<Part> = (0..parts)
        .map(|at| {
            let mut part: Part = zeroed();
            part.place = [at, 2, at - 20, 0, 0, 1, 1, 0, 0];
            part.shape = match at % 3 {
                2 => ptr::null(),
                kind => &raw const shapes[kind as usize],
            };
            part.flags = at as u8 & 3;
            part
        })
        .collect();
    let pointers: Vec<PartPointer> = parts.iter().map(PartPointer::to).collect();
    let mut place: Box<RigidPlace> = Box::new(zeroed());
    place.origin = [9.0, -4.0, 1.0];
    let mut rigid: Box<Rigid> = Box::new(zeroed());
    rigid.place = &raw const *place;
    rigid.velocity = [0.5, 0.0, -1.0];
    rigid.spin = [0.0, 0.25, 0.5];
    let mut body: Box<Body> = Box::new(zeroed());
    body.table = table;
    body.id = id;
    let all = pointers.as_ptr_range();
    (body.parts, body.parts_end) = (all.start, all.end);
    Creation {
        body_at: &raw const *body,
        rigid_at: &raw const *rigid,
        body,
        _rigid: rigid,
        _place: place,
        parts,
        _pointers: pointers,
    }
}

/// Runs the model's loop over four creations, one of them without parts, and a fifth that has no rigid body. `change`
/// adjusts the setup first.
fn run(mode: LeverMode, counters: &BuoyancyCounters, change: impl FnOnce(&mut Setup)) -> Vec<Done> {
    let shapes: [Shape; 2] = [[2, 3, 1], [1, 1, 4]].map(|size| {
        let mut shape: Shape = zeroed();
        shape.friction = 0.5;
        shape.size = size;
        shape.centre = size.map(|blocks| blocks as f32 * 0.125);
        shape
    });
    let mut creations = [
        made(7, 31, &MOVING, &shapes),
        made(8, 0, &MOVING, &shapes),
        made(9, 40, &FIXED, &shapes),
        made(10, 40, &MOVING, &shapes),
        made(11, 5, &MOVING, &shapes),
    ];
    creations[4].rigid_at = ptr::null();
    assert!(
        creations
            .iter()
            .all(|of| ptr::eq(&raw const *of.body, of.body_at))
    );
    let table = ShapeTable::of(model_bounds);
    let shape = CollisionShape {
        table: &raw const table,
        kind: BOX,
    };
    let mut ghost: Box<SweptObject> = Box::new(zeroed());
    ghost.transform[3] = [0.0, 0.0, 1.5, 1.0];
    ghost.shape = &raw const shape;
    let mut water: Box<Water> = Box::new(zeroed());
    water.ghost = &raw const *ghost;
    water.kind = DENSE;
    let mut world: Box<World> = Box::new(zeroed());
    world.physics = 0x1000;
    let mut setup = Setup {
        bodies: creations.as_ptr(),
        len: creations.len(),
        world: &raw const *world,
        water: &raw const *water,
        listener: 1,
        moment: 1,
        off_by: 0.0,
    };
    change(&mut setup);
    SETUP.set(Some(setup));
    DONE.take();
    // SAFETY: the model ignores both numbers.
    unsafe { go_through(&game(), mode, counters, 0, 0) };
    SETUP.set(None);
    let mut done = DONE.take();
    // Each run allocates its own parts, so a part is identified by its index among all of them.
    let parts: Vec<usize> = creations
        .iter()
        .flat_map(|creation| &creation.parts)
        .map(|part| ptr::from_ref(part) as usize)
        .collect();
    for done in &mut done {
        if let Done::Flags(part, _) = done {
            *part = parts.iter().position(|at| at == part).expect("a part");
        }
    }
    done
}

#[test]
fn ours_does_what_the_game_s_loop_does_in_the_same_order() {
    let counters = BuoyancyCounters::new();
    let game = run(LeverMode::Off, &counters, |_| ());
    let queued = game
        .iter()
        .filter(|done| matches!(done, Done::Queued(..)))
        .count();
    assert!(
        queued > 20 && game.len() > queued,
        "{queued} of {}",
        game.len()
    );
    assert_eq!(counters.parts.get(), 0);
    let ours = run(LeverMode::On, &counters, |_| ());
    assert_eq!(ours, game);
    assert_eq!((counters.parts.get(), counters.left.get()), (111, 0));
    let held = run(LeverMode::On, &counters, |setup| setup.moment = 8);
    assert!(matches!(held.last(), Some(Done::Queued(0x12f0, _))));
}

#[test]
fn a_creation_the_loop_would_not_push_is_left_to_it() {
    let counters = BuoyancyCounters::new();
    let changes: [fn(&mut Setup); 3] = [
        |setup| setup.world = ptr::null(),
        |setup| setup.water = ptr::null(),
        |setup| setup.moment = 2,
    ];
    for (at, change) in changes.into_iter().enumerate() {
        run(LeverMode::On, &counters, change);
        assert_eq!(counters.left.get(), 4 * (at as u64 + 1));
    }
    assert_eq!(counters.parts.get(), 0);
}

#[test]
fn nothing_listens_and_no_flags_change() {
    let done = run(LeverMode::On, &BuoyancyCounters::new(), |setup| {
        setup.listener = 0
    });
    assert!(!done.is_empty() && done.iter().all(|done| matches!(done, Done::Queued(..))));
}

#[test]
fn a_game_with_other_sums_keeps_its_loop() {
    let counters = BuoyancyCounters::new();
    run(LeverMode::On, &counters, |setup| setup.off_by = 0.5);
    assert_eq!((counters.parts.get(), counters.left.get()), (0, 4));
}

#[test]
fn check_mode_leaves_the_loop_to_the_game_and_counts_its_pushes() {
    let counters = BuoyancyCounters::new();
    let game = run(LeverMode::Off, &counters, |_| ());
    let checked = run(LeverMode::Check, &counters, |_| ());
    assert_eq!(checked, game);
    let queued = game
        .iter()
        .filter(|done| matches!(done, Done::Queued(..)))
        .count() as u64;
    assert_eq!((counters.equal.get(), counters.differed.get()), (queued, 0));
}

#[test]
fn a_push_that_is_not_ours_or_does_not_come_is_a_difference() {
    let impulse = |x: f32| {
        let mut impulse: Impulse = zeroed();
        impulse.force.0[0] = x;
        impulse
    };
    let act = |x, flags| Act {
        part: ptr::null(),
        impulse: impulse(x),
        flags,
    };
    let mut checked = Checked::new();
    checked.body_starts(5);
    for (x, flags) in [
        (1.0, None),
        (2.0, Some(1)),
        (3.0, Some(1)),
        (0.0, None),
        (4.0, None),
        (5.0, None),
    ] {
        checked.expect(&act(x, flags));
    }
    checked.queued(5, &impulse(1.0));
    checked.flagged(ptr::null(), 1);
    checked.queued(5, &impulse(2.0));
    // Flags that did not change, a zero of the other sign, and another queue.
    checked.queued(5, &impulse(3.0));
    checked.queued(5, &impulse(-0.0));
    checked.queued(6, &impulse(4.0));
    checked.body_ends();
    assert_eq!(checked.take_counts(), (2, 4));
    // A body left to the game is not compared.
    checked.queued(5, &impulse(1.0));
    assert_eq!(checked.take_counts(), (0, 0));
}

#[test]
fn flags_changed_with_no_push_after_them_are_a_difference() {
    let mut checked = Checked::new();
    checked.body_starts(5);
    checked.flagged(ptr::null(), 1);
    checked.flagged(ptr::null(), 1);
    assert_eq!(checked.take_counts(), (0, 1));
    checked.body_ends();
    assert_eq!(checked.take_counts(), (0, 1));
    // Flag changes in a body left to the game do not count.
    checked.flagged(ptr::null(), 1);
    checked.body_ends();
    checked.body_starts(5);
    checked.body_ends();
    assert_eq!(checked.take_counts(), (0, 0));
}

#[test]
fn a_shape_is_asked_for_once_and_a_dense_liquid_raises_its_density() {
    let mut shape: Shape = zeroed();
    shape.size = [1, 2, 3];
    let mut shapes = Shapes::default();
    // SAFETY: a live shape and no map.
    let of = |shapes: &mut Shapes, shape: &Shape, dense| unsafe {
        *shapes.of(shape, dense, ptr::null())
    };
    let first = of(&mut shapes, &shape, true);
    assert_eq!((first.size, first.density), ([1.0, 2.0, 3.0], 7.0));
    shape.size = [9, 9, 9];
    assert_eq!(of(&mut shapes, &shape, true).size, [1.0, 2.0, 3.0]);
    shapes.0.clear();
    let again = of(&mut shapes, &shape, false);
    assert_eq!((again.size, again.density), ([9.0; 3], 0.0));
}
