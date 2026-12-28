use std::cell::Cell;
use std::ffi::c_void;
use std::{mem, ptr};

use super::super::{Call, Lever, MIN_PARTS, Watch};
use super::*;
use crate::config::LeverMode;
use crate::game::bullet::compound::PairCache;
use crate::game::bullet::contact::test_proxies::{TestProxy, WATER_VTABLE};
use crate::game::bullet::convex::test_algorithms::{TestAlgorithm, manifold_of};
use crate::game::bullet::ghost::test_ghosts::TestGhost;
use crate::game::bullet::islands::test_objects::body_with_flags;
use crate::game::bullet::shape::ShapeTable;
use crate::game::bullet::test_objects::array_to_read;
use crate::game::buoyancy::Water;
use crate::hooks::optimization::test_choices::Choices;
use crate::stats::TriggerOnceCounters;

const CONVEX_VTABLE: usize = 0x7112_b600;
const HALF: [f32; 3] = [8.0, 6.0, 4.0];
/// Any type that is not a box.
const HULL: i32 = 4;
static MANAGER: usize = 0x3300;

thread_local! {
    static WATER: Cell<*const Water> = const { Cell::new(ptr::null()) };
    static CALLS: Cell<u32> = const { Cell::new(0) };
    /// If set, the algorithms and how many of them the next call to `model_process` leaves without points.
    static LEAVES: Cell<Option<(*mut TestAlgorithm, usize)>> = const { Cell::new(None) };
}

unsafe extern "C-unwind" fn model_find(manager: usize, _: u32, _: bool) -> *const Water {
    assert_eq!(manager, MANAGER);
    WATER.get()
}

unsafe extern "C-unwind" fn model_bounds(
    _: *const CollisionShape,
    at: *const Aligned<Matrix>,
    least: *mut Aligned<[f32; 4]>,
    most: *mut Aligned<[f32; 4]>,
) {
    let [x, y, z] = HALF;
    // SAFETY: the lever's own matrix and output buffers.
    unsafe {
        assert_eq!((*at).0, IDENTITY);
        *least = Aligned([-x, -y, -z, 0.0]);
        *most = Aligned([x, y, z, 0.0]);
    }
}

unsafe extern "C-unwind" fn model_process(
    _: *mut CompoundAlgorithm,
    _: *const ObjectWrapper,
    _: *const ObjectWrapper,
    _: *const c_void,
    _: *mut c_void,
) {
    CALLS.set(CALLS.get() + 1);
    if let Some((algorithms, count)) = LEAVES.take() {
        for index in 0..count {
            // SAFETY: the scene's algorithms, which are not borrowed during the call.
            unsafe { (*algorithms.add(index)).set_points(0) };
        }
    }
}

/// Lists the manifold of every part's algorithm, whatever its class, as the game's function does.
unsafe extern "C-unwind" fn model_manifolds(algorithm: *mut CompoundAlgorithm, to: *mut c_void) {
    let to = to.cast::<AlignedArray<*mut PersistentManifold>>();
    // SAFETY: the scene's algorithm, whose pairs hold test algorithms, and the lever's list, whose buffer has room for
    // all of them.
    unsafe {
        for pair in islands::elements(&raw const (*(*algorithm).pairs).pairs) {
            if pair.algorithm.is_null() {
                continue;
            }
            let (size, data) = islands::array_parts(to);
            data.add(size as usize).write(manifold_of(pair.algorithm));
            islands::set_size(to, size + 1);
        }
    }
}

/// A game in which no water is found.
pub(in super::super) fn no_water() -> Game {
    WATER.set(ptr::null());
    Game {
        find_water: model_find,
        triggers: &raw const MANAGER,
        convex_vtable: CONVEX_VTABLE,
    }
}

fn at(x: f32, y: f32, z: f32) -> Matrix {
    let mut place = IDENTITY;
    place[3] = [x, y, z, 0.0];
    place
}

/// A quarter turn about z, then a translation.
fn turned(x: f32, y: f32, z: f32) -> Matrix {
    let mut place = at(x, y, z);
    (place[0], place[1]) = ([0.0, -1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]);
    place
}

/// A name and a change to a scene whose anchor holds.
type Case = (&'static str, fn(&mut Scene));

/// A creation of boxes in the water's list, each with a touching point.
struct Scene {
    children: Vec<Child>,
    shapes: Vec<CollisionShape>,
    algorithms: Vec<TestAlgorithm>,
    pairs: Vec<ChildPair>,
    algorithm: Box<CompoundAlgorithm>,
    revision: i32,
    place: Matrix,
    water: Matrix,
    water_kind: i32,
    names: [u8; 3],
    /// The trigger that is found belongs to another ghost.
    stranger: bool,
    anchors: Anchors,
    counters: TriggerOnceCounters,
}

impl Scene {
    fn new(middles: &[[f32; 3]]) -> Self {
        let mut scene = Self {
            children: Vec::new(),
            shapes: Vec::new(),
            algorithms: Vec::new(),
            pairs: Vec::new(),
            // SAFETY: a compound algorithm is bytes, integers and pointers.
            algorithm: Box::new(unsafe { mem::zeroed() }),
            revision: 0,
            place: IDENTITY,
            water: IDENTITY,
            water_kind: BOX,
            names: [0; 3],
            stranger: false,
            anchors: Anchors::new(),
            counters: TriggerOnceCounters::new(),
        };
        for (index, &[x, y, z]) in middles.iter().enumerate() {
            // SAFETY: a child and a pair are numbers and pointers.
            let (mut child, mut pair): (Child, ChildPair) =
                unsafe { (mem::zeroed(), mem::zeroed()) };
            child.place = at(x, y, z);
            let mut algorithm = TestAlgorithm::with_manifold(true, 0).of_class(CONVEX_VTABLE);
            algorithm.set_distances(&[0.01, -0.5]);
            pair.child = index as i32;
            pair.algorithm = algorithm.pointer();
            scene.children.push(child);
            scene.shapes.push(CollisionShape {
                table: ptr::null(),
                kind: BOX,
            });
            scene.algorithms.push(algorithm);
            scene.pairs.push(pair);
        }
        scene
    }

    // `MIN_PARTS` parts, all at the same position.
    fn block(middle: [f32; 3]) -> Self {
        Self::new(&vec![middle; MIN_PARTS as usize])
    }

    fn call<T>(&mut self, call: impl FnOnce(&Self, &Game, [&ObjectWrapper; 2]) -> T) -> T {
        // SAFETY: both are numbers and pointers; the arrays are set below.
        let (mut shape, mut cache): (CompoundShape, PairCache) =
            unsafe { (mem::zeroed(), mem::zeroed()) };
        for (child, shape) in self.children.iter_mut().zip(&self.shapes) {
            child.shape = ptr::from_ref(shape).cast();
        }
        shape.children = array_to_read(&self.children);
        shape.revision = self.revision;
        cache.pairs = array_to_read(&self.pairs);
        self.algorithm.pairs = &cache;
        let body = body_with_flags(0);
        let proxy = TestProxy::with_vtable(WATER_VTABLE);
        let algorithm = ptr::from_mut(&mut *self.algorithm);
        let ghost = TestGhost::holding(&[(&body, algorithm.cast())], proxy.pointer());
        let game = no_water();
        let mut trigger = Water::of(if self.stranger {
            ptr::null()
        } else {
            ptr::from_ref(ghost.object()).cast()
        });
        trigger.names = self.names;
        WATER.set(&trigger);
        let table = ShapeTable::of(model_bounds);
        let pool = CollisionShape {
            table: &table,
            kind: self.water_kind,
        };
        let creation = ObjectWrapper::over(&body)
            .with_shape(ptr::from_ref(&shape).cast())
            .at(&self.place);
        let water = ObjectWrapper::over(ghost.object())
            .with_shape(ptr::from_ref(&pool).cast())
            .at(&self.water);
        call(self, &game, [&creation, &water])
    }

    fn pair<T>(&mut self, call: impl FnOnce(Option<Pair>) -> T) -> T {
        self.call(|scene, game, [creation, water]| {
            // SAFETY: the scene's live objects.
            call(unsafe { Pair::of(game, &*scene.algorithm, creation, water) })
        })
    }

    fn deepest(&mut self) -> Option<Anchor> {
        self.pair(|pair| pair?.deepest())
    }

    fn holds(&mut self, part: usize) -> bool {
        let anchor = Anchor {
            deep: part,
            touching: part,
        };
        self.pair(|pair| pair.is_some_and(|pair| pair.holds(anchor)))
    }

    /// Runs a call from the water's own list and returns whether the game's function ran.
    fn reaches_the_game(&mut self, mode: LeverMode) -> bool {
        CALLS.set(0);
        self.call(|scene, game, [creation, water]| {
            let lever = Lever {
                process: model_process,
                manifolds: model_manifolds,
                water_vtable: WATER_VTABLE,
                mode,
                counters: &scene.counters,
                watch: &Watch::new(),
                game,
                anchors: &scene.anchors,
            };
            let call = Call {
                algorithm: ptr::from_ref(&*scene.algorithm).cast_mut(),
                wrappers: [creation, water],
                info: ptr::null(),
                result: ptr::null_mut(),
            };
            // SAFETY: the scene's live objects.
            unsafe { lever.run(call) };
        });
        CALLS.get() == 1
    }

    fn counted(&self) -> [u64; 3] {
        let counters = &self.counters;
        [&counters.own, &counters.touching, &counters.lost].map(|counter| counter.get())
    }
}

#[test]
fn a_part_holds_only_as_deep_as_deep_under_every_side() {
    let [x, y, z] = HALF;
    for (axis, half) in [x, y, z].into_iter().enumerate() {
        for side in [-1.0, 1.0] {
            let mut middle = [0.0; 3];
            middle[axis] = side * (half - DEEP * 1.1);
            assert!(Scene::new(&[middle]).holds(0));
            middle[axis] = side * (half - DEEP * 0.9);
            assert!(!Scene::new(&[middle]).holds(0));
        }
    }
    assert!(!Scene::new(&[[f32::NAN, 0.0, 0.0]]).holds(0));
}

#[test]
fn the_places_of_the_creation_and_of_the_water_are_followed() {
    // The part's centre is at (100, 207, 0) in the world, 7 from the water's centre along y.
    let mut scene = Scene::new(&[[-5.0, 0.0, 0.0]]);
    scene.place = turned(100.0, 212.0, 0.0);
    scene.water = at(100.0, 200.0, 0.0);
    assert!(!scene.holds(0));
    // Turned, the water's long side is along y.
    scene.water = turned(100.0, 200.0, 0.0);
    assert!(scene.holds(0));
    scene.place[3][1] += 1.0;
    assert!(!scene.holds(0));
}

#[test]
fn a_place_is_deep_where_it_is_when_worked_out_in_double() {
    let mut choices = Choices::new(29);
    let mut deep = 0;
    for _ in 0..2000 {
        let middle: [f32; 3] = std::array::from_fn(|_| choices.float(-9.0, 9.0));
        let angle = choices.float(-3.0, 3.0);
        let (sin, cos) = angle.sin_cos();
        let mut scene = Scene::new(&[middle]);
        let (dx, dz) = (choices.float(-3000.0, 3000.0), choices.float(-50.0, 50.0));
        scene.place = at(dx, 0.0, dz);
        (scene.place[1], scene.place[2]) = ([0.0, cos, -sin, 0.0], [0.0, sin, cos, 0.0]);
        scene.water = at(dx, 0.0, dz);
        let [x, y, z] = middle.map(f64::from);
        let (sin, cos) = (f64::from(sin), f64::from(cos));
        let world = [x, cos * y - sin * z, sin * y + cos * z];
        let under = (0..3).map(|axis| f64::from(HALF[axis]) - world[axis].abs());
        let under = under.fold(f64::INFINITY, f64::min) - f64::from(DEEP);
        if under.abs() > 0.002 {
            assert_eq!(scene.holds(0), under > 0.0, "{middle:?} {angle}");
            deep += u32::from(under > 0.0);
        }
    }
    assert!((400..1600).contains(&deep), "{deep}");
}

#[test]
fn the_deepest_box_becomes_the_anchor_with_the_first_part_that_touches() {
    let middles = [
        [0.0, 0.0, 3.0],
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 9.0],
    ];
    let mut scene = Scene::new(&middles);
    let anchor = |deep, touching| Some(Anchor { deep, touching });
    assert_eq!(scene.deepest(), anchor(1, 0));
    // On a ship too, the deep box has no point the lever reads.
    scene.pairs[1].algorithm = ptr::null();
    scene.algorithms[0].set_distances(&[0.0, 0.01]);
    assert_eq!(scene.deepest(), anchor(1, 2));
    scene.shapes[1].kind = HULL;
    assert_eq!(scene.deepest(), anchor(2, 2));
    scene.shapes[2].kind = HULL;
    assert_eq!(scene.deepest(), anchor(0, 2));
    scene.pairs.truncate(2);
    assert_eq!(scene.deepest(), None);
}

#[test]
fn an_anchor_no_longer_holds_once_its_part_is_another_or_does_not_touch() {
    let changes: [Case; 6] = [
        ("another revision", |scene| scene.revision = 1),
        ("no pairs", |scene| scene.pairs.clear()),
        ("no children", |scene| scene.children.clear()),
        ("no point", |scene| scene.algorithms[0].set_points(0)),
        ("another class", |scene| {
            let algorithm = TestAlgorithm::with_manifold(true, 1).of_class(CONVEX_VTABLE + 8);
            scene.pairs[0].algorithm = algorithm.pointer();
            scene.algorithms.push(algorithm);
        }),
        ("not a box", |scene| scene.shapes[0].kind = HULL),
    ];
    for (what, change) in changes {
        let mut scene = Scene::new(&[[0.0; 3]; 2]);
        assert!(scene.holds(0));
        change(&mut scene);
        assert!(!scene.holds(0), "{what}");
    }
}

#[test]
fn a_water_that_is_more_than_a_box_of_bodies_is_the_games() {
    let changes: [fn(&mut Scene); 5] = [
        |scene| scene.names[0] = 1,
        |scene| scene.names[1] = 1,
        |scene| scene.names[2] = 1,
        |scene| scene.water_kind = HULL,
        |scene| scene.stranger = true,
    ];
    for change in changes {
        let mut scene = Scene::block([0.0; 3]);
        assert!(scene.pair(|pair| pair.is_some()));
        change(&mut scene);
        assert!(scene.pair(|pair| pair.is_none()));
        for _ in 0..3 {
            assert!(scene.reaches_the_game(LeverMode::On));
        }
        assert_eq!(scene.counted(), [3, 0, 0]);
    }
}

#[test]
fn on_works_the_pair_out_until_a_part_is_deep_and_again_when_it_no_longer_is() {
    let mut scene = Scene::block([0.0, 0.0, 3.99]);
    let runs = |scene: &mut Scene| [0; 3].map(|_| scene.reaches_the_game(LeverMode::On));
    assert_eq!(runs(&mut scene), [true; 3]);
    scene.place = at(0.0, 0.0, -1.0);
    assert_eq!(runs(&mut scene), [true, false, false]);
    scene.place = at(0.0, 0.0, 0.0);
    assert_eq!(runs(&mut scene), [true; 3]);
    scene.place = at(0.0, 0.0, -1.0);
    assert_eq!(runs(&mut scene), [true, false, false]);
    assert_eq!(scene.counted(), [8, 4, 0]);
}

#[test]
fn check_makes_every_call_and_counts_a_creation_that_did_not_touch() {
    let mut scene = Scene::block([0.0; 3]);
    for _ in 0..3 {
        assert!(scene.reaches_the_game(LeverMode::Check));
    }
    assert_eq!(scene.counted(), [1, 2, 0]);
    LEAVES.set(Some((
        scene.algorithms.as_mut_ptr(),
        scene.algorithms.len(),
    )));
    assert!(scene.reaches_the_game(LeverMode::Check));
    assert_eq!(scene.counted(), [1, 3, 1]);
}

#[test]
fn check_goes_on_for_as_long_as_on_would_and_sees_the_points_of_two_boxes() {
    let mut scene = Scene::block([0.0; 3]);
    assert!(scene.reaches_the_game(LeverMode::Check));
    // The anchor's part leaves the water while another stays in it, a box handled by the game's box-box algorithm.
    for algorithm in &mut scene.algorithms {
        algorithm.set_points(0);
    }
    let mut boxes = TestAlgorithm::with_manifold(true, 0).of_class(CONVEX_VTABLE + 8);
    boxes.set_distances(&[-0.5]);
    scene.pairs[5].algorithm = boxes.pointer();
    scene.algorithms.push(boxes);
    assert!(scene.reaches_the_game(LeverMode::Check));
    assert_eq!(scene.counted(), [1, 1, 0]);
    // In on mode the point would still be there. Here the game has cleared it, so the pair is computed again.
    assert!(scene.reaches_the_game(LeverMode::On));
    assert_eq!(scene.counted(), [2, 1, 0]);
}

#[test]
fn the_oldest_anchor_makes_room_for_one_too_many() {
    let anchors = Anchors::new();
    let shape = ptr::without_provenance::<CompoundShape>;
    let algorithm = |index: usize| (ptr::without_provenance(8 + index * 8), shape(8));
    let anchor = |deep| Some(Anchor { deep, touching: 0 });
    for index in 0..=MOST {
        anchors.set(algorithm(index), anchor(index));
    }
    assert_eq!(anchors.of(algorithm(0)), None);
    assert_eq!(anchors.of(algorithm(MOST)), anchor(MOST));
    anchors.set(algorithm(1), anchor(70));
    assert_eq!(anchors.of(algorithm(1)), anchor(70));
    anchors.set(algorithm(1), None);
    assert_eq!(anchors.of(algorithm(1)), None);
    assert_eq!(anchors.of(algorithm(2)), anchor(2));
    // The same algorithm address with another creation's shape.
    assert_eq!(anchors.of((algorithm(2).0, shape(16))), None);
    anchors.set((algorithm(2).0, shape(16)), anchor(5));
    assert_eq!(anchors.of(algorithm(2)), None);
}
