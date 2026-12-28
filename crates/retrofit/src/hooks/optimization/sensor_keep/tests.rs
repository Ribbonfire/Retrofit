use std::cell::Cell;
use std::ptr;

use super::*;
use crate::game::bullet::compound::CollisionShape;

/// The fields of a compound shape that the lever reads: type and revision.
#[repr(C, align(16))]
struct Shape {
    head: CollisionShape,
    _middle: [u8; 0x58],
    revision: i32,
    _rest: i32,
}

struct World {
    proxies: Vec<Proxy>,
    /// The fraction the model's narrow sweep reports, and how many times it ran.
    found: Cell<f32>,
    collided: Cell<u32>,
}

unsafe extern "C-unwind" fn by_mask(callback: *const Callback, proxy: *const Proxy) -> bool {
    // SAFETY: the test's own callback and proxy.
    unsafe { (*callback).mask & (*proxy).group != 0 }
}

static GAME_VTABLE: CallbackVtable = CallbackVtable {
    destroy: 0,
    needs_collision: by_mask,
    add_result: 0,
};

/// An outline of the game's sweep: every proxy is offered to the callback, and each accepted one is collided.
unsafe extern "C-unwind" fn model(
    world: *const c_void,
    _shape: *const c_void,
    _from: *const Matrix,
    _to: *const Matrix,
    callback: *mut Callback,
    _penetration: f32,
) {
    // SAFETY: the test's own world and callback. Only the sensor's callback accepts a proxy.
    unsafe {
        let world = &*world.cast::<World>();
        for proxy in &world.proxies {
            if !((*(*callback).vtable).needs_collision)(callback, proxy) {
                continue;
            }
            world.collided.set(world.collided.get() + 1);
            if world.found.get() < (*callback).fraction {
                let callback = callback.cast::<SensorCallback>();
                (*callback).base.fraction = world.found.get();
                (*callback).normal = [0.0, 0.0, 1.0, 0.0];
                (*callback).point = [world.found.get(); 4];
                (*callback).hit = proxy.object;
                (*callback).hit_shape = 77;
            }
        }
    }
}

/// Stand-ins for the vtables of btRigidBody and btCollisionObject.
const BODY: usize = 0x1000;
const STILL: usize = 0x2000;

const PLACE: Matrix = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [4.0, 5.0, 6.0, 1.0],
];

/// A creation with a sensor on it and another one in front of the sensor.
struct Scene {
    world: World,
    objects: Vec<SweptObject>,
    shapes: Vec<Shape>,
    from: Matrix,
    counters: SensorKeepCounters,
    own_object: usize,
    own_shape: i32,
    shapes_given: u64,
}

impl Scene {
    fn new() -> Self {
        let shapes: Vec<Shape> = (0..2)
            .map(|_| Shape {
                head: CollisionShape {
                    table: ptr::null(),
                    kind: COMPOUND,
                },
                _middle: [0; 0x58],
                revision: 9,
                _rest: 0,
            })
            .collect();
        let objects: Vec<SweptObject> = shapes
            .iter()
            .map(|shape| SweptObject::new(BODY, PLACE, ptr::from_ref(shape).cast()))
            .collect();
        let proxies = (1..)
            .zip(&objects)
            .map(|(id, object)| Proxy {
                object,
                group: 1,
                mask: -1,
                id,
            })
            .collect();
        Self {
            world: World {
                proxies,
                found: Cell::new(0.5),
                collided: Cell::new(0),
            },
            objects,
            shapes,
            from: PLACE,
            counters: SensorKeepCounters::new(),
            own_object: 0,
            own_shape: 3,
            shapes_given: 0,
        }
    }

    /// Runs one look and returns the hit fraction, the part hit, and whether the game collided anything.
    fn look(&self, mode: LeverMode) -> (f32, i32, bool) {
        let mut callback = SensorCallback::new(&GAME_VTABLE, self.own_shape);
        callback.own_object = &raw const self.objects[self.own_object];
        let before = self.world.collided.get();
        let sweep = Sweep {
            game: model,
            body_vtables: [BODY, STILL],
            shapes_given: self.shapes_given,
            world: (&raw const self.world).cast(),
            shape: ptr::null(),
            from: &self.from,
            to: &PLACE,
            penetration: 0.0,
        };
        // SAFETY: the test's own world, sweep and callback.
        unsafe { look(&sweep, mode, &self.counters, &mut callback) };
        (
            callback.base.fraction,
            callback.hit_shape,
            self.world.collided.get() != before,
        )
    }
}

#[test]
fn a_look_with_nothing_changed_has_the_last_answer_without_the_sweep() {
    let scene = Scene::new();
    assert_eq!(scene.look(LeverMode::On), (0.5, 77, true));
    for _ in 0..3 {
        assert_eq!(scene.look(LeverMode::On), (0.5, 77, false));
    }
    assert_eq!(scene.counters.looks.get(), 4);
    assert_eq!(scene.counters.kept.get(), 3);
}

#[test]
fn a_look_with_an_object_that_never_moves_near_is_kept_too() {
    let mut scene = Scene::new();
    scene.objects[1].vtable = STILL;
    assert!(scene.look(LeverMode::On).2);
    assert!(!scene.look(LeverMode::On).2);
    scene.shapes[1].revision += 1;
    assert!(scene.look(LeverMode::On).2);
}

#[test]
fn a_look_that_met_nothing_is_kept_too() {
    let scene = Scene::new();
    scene.world.found.set(1.0);
    assert_eq!(scene.look(LeverMode::On), (1.0, -1, true));
    assert_eq!(scene.look(LeverMode::On), (1.0, -1, false));
}

#[test]
fn any_change_near_the_sensor_has_the_game_sweep_again() {
    let mut scene = Scene::new();
    let changes: [fn(&mut Scene); 10] = [
        |scene| scene.objects[1].transform[3][0] = 4.000_000_5,
        |scene| scene.objects[0].transform[0][1] = -0.0,
        |scene| scene.shapes_given += 1,
        |scene| scene.objects[1].user_pointer = ptr::dangling::<u8>().cast(),
        |scene| scene.shapes[1].revision += 1,
        |scene| scene.world.proxies[1].id += 1,
        |scene| scene.world.proxies.swap(0, 1),
        |scene| scene.objects[1].shape = scene.objects[0].shape,
        |scene| scene.from[3][2] = 6.5,
        |scene| {
            scene.world.proxies.pop();
        },
    ];
    scene.look(LeverMode::On);
    for (at, change) in changes.into_iter().enumerate() {
        assert!(!scene.look(LeverMode::On).2, "before change {at}");
        change(&mut scene);
        assert!(scene.look(LeverMode::On).2, "after change {at}");
    }
}

#[test]
fn a_body_the_sensor_s_callback_keeps_out_does_not_count() {
    let mut scene = Scene::new();
    scene.world.proxies[1].group = 0;
    scene.look(LeverMode::On);
    scene.objects[1].transform[3][0] = 9.0;
    assert!(!scene.look(LeverMode::On).2);
}

#[test]
fn a_look_with_another_kind_of_shape_or_object_near_is_left_to_the_game() {
    let others: [fn(&mut Scene); 2] = [
        |scene| scene.shapes[1].head.kind = COMPOUND + 1,
        |scene| scene.objects[1].vtable = BODY + 8,
    ];
    for other in others {
        let mut scene = Scene::new();
        other(&mut scene);
        for _ in 0..2 {
            assert_eq!(scene.look(LeverMode::On), (0.5, 77, true));
        }
        assert_eq!(scene.counters.others.get(), 2);
        assert_eq!(scene.counters.kept.get(), 0);
    }
}

#[test]
fn two_sensors_keep_their_own_answers() {
    let mut scene = Scene::new();
    scene.look(LeverMode::On);
    scene.own_shape = 4;
    scene.world.found.set(0.25);
    assert_eq!(scene.look(LeverMode::On), (0.25, 77, true));
    scene.own_shape = 3;
    assert_eq!(scene.look(LeverMode::On), (0.5, 77, false));
    // The same part index on another body.
    scene.own_object = 1;
    scene.world.found.set(0.125);
    assert_eq!(scene.look(LeverMode::On), (0.125, 77, true));
    scene.own_object = 0;
    assert_eq!(scene.look(LeverMode::On), (0.5, 77, false));
}

#[test]
fn check_mode_has_the_game_s_answer_and_counts_a_change_the_lever_missed() {
    let scene = Scene::new();
    scene.look(LeverMode::Check);
    assert_eq!(scene.look(LeverMode::Check), (0.5, 77, true));
    scene.world.found.set(0.75);
    assert_eq!(scene.look(LeverMode::Check), (0.75, 77, true));
    assert_eq!(scene.counters.equal.get(), 1);
    assert_eq!(scene.counters.differed.get(), 1);
}

#[test]
fn off_leaves_the_look_to_the_game() {
    let scene = Scene::new();
    for _ in 0..2 {
        assert_eq!(scene.look(LeverMode::Off), (0.5, 77, true));
    }
    assert_eq!(scene.counters.looks.get(), 0);
}

#[test]
fn a_full_memory_forgets_and_goes_on() {
    let mut scene = Scene::new();
    for own_shape in 0..=MOST as i32 {
        scene.own_shape = own_shape;
        scene.look(LeverMode::On);
    }
    assert!(!scene.look(LeverMode::On).2);
    scene.own_shape = 0;
    assert!(scene.look(LeverMode::On).2);
}
