use std::ffi::c_int;
use std::ptr;

use super::proof::{agree, turn_alike};
use super::*;
use crate::game::creation::{Kind, Part};
use crate::game::lift::test_sets::TestSet;

const WOOD: Kind = [1, 0];
const FIXED: Kind = [2, 0];

/// With this middle, the space above the lift covers blocks 8 to 12, 18 to 22 and 5 to 6.
const MIDDLE: [i32; 3] = [10, 20, 5];

/// Stands in for the game's function: the flags depend on the kind and on the body the shape names.
unsafe extern "C-unwind" fn flags(shape: *const Shape, room: *mut u8) -> *const u8 {
    // SAFETY: a shape and room of these tests.
    unsafe {
        let fixed = (*(*shape).part).kind == FIXED;
        let body = (*shape).body.object;
        let stays = !body.is_null() && (*body).flags & STAYS != 0;
        *room = if fixed || stays { STAYS } else { 0 };
        room
    }
}

/// Stands in for the game's rotation: each side lies along the axis of its direction.
unsafe extern "C-unwind" fn turn(
    sides: *const [i32; 3],
    room: *mut Turned,
    third: *const [i32; 3],
    second: *const [i32; 3],
    first: *const [i32; 3],
) -> *mut Turned {
    let mut along = [0; 3];
    // SAFETY: the lever's own arrays and room.
    unsafe {
        for (side, arrow) in (*sides).into_iter().zip([*first, *second, *third]) {
            let axis = arrow.iter().position(|&step| step != 0).expect("an arrow");
            along[axis] = side * arrow[axis];
        }
        *room = Turned::plain(along);
    }
    room
}

/// Stands in for the game's overlap test: two boxes overlap if they share a block on every axis.
unsafe extern "C-unwind" fn meet(
    one: *const Turned,
    place: *const [i32; 3],
    other: *const Turned,
    corner: *const [i32; 3],
) -> c_int {
    // SAFETY: the lever's own arrays.
    let (one, place, other, corner) = unsafe { (&*one, *place, &*other, *corner) };
    let blocks = |from: i32, side: i32| from.min(from + side)..from.max(from + side);
    let shared = |axis: usize| {
        let its = blocks(corner[axis], other.sides[axis]);
        blocks(place[axis], one.sides[axis]).any(|block| its.contains(&block))
    };
    if (0..3).all(shared) { OVERLAP } else { 0 }
}

const GAME: Game = Game { flags, turn, meet };

fn zeroed<T>() -> T {
    // SAFETY: used only for the game's structs of numbers and pointers, for which zero is valid.
    unsafe { mem::zeroed() }
}

/// A shape with these sides, not rotated.
fn shape(kind: Kind, corner: [i32; 3], sides: [i32; 3]) -> (Shape, Part) {
    let mut part: Part = zeroed();
    (part.kind, part.sides) = (kind, sides);
    let mut shape: Shape = zeroed();
    (shape.corner, shape.first, shape.third) = (corner, [1, 0, 0], [0, 0, 1]);
    (shape, part)
}

/// Bodies of one shape each, on the lift or beside it.
struct Scene {
    bodies: Vec<Body>,
    shapes: Vec<Shape>,
    _parts: Vec<Part>,
    _lists: Vec<[Shared<Shape>; 1]>,
    last: Cell<Place>,
    counters: LiftPlaceCounters,
}

impl Scene {
    fn new(shapes: Vec<(Shape, Part)>, body_flags: u8) -> Self {
        let (mut shapes, parts): (Vec<Shape>, Vec<Part>) = shapes.into_iter().unzip();
        let mut bodies: Vec<Body> = shapes.iter().map(|_| Body::empty(body_flags)).collect();
        for ((shape, part), body) in shapes.iter_mut().zip(&parts).zip(&mut bodies) {
            shape.part = part;
            shape.body.object = body;
        }
        let lists: Vec<_> = shapes
            .iter_mut()
            .map(|shape| {
                [Shared {
                    object: &raw mut *shape,
                    count: ptr::null_mut(),
                }]
            })
            .collect();
        for (body, list) in bodies.iter_mut().zip(&lists) {
            (body.first, body.end) = (list.as_ptr_range().start, list.as_ptr_range().end);
        }
        Self {
            bodies,
            shapes,
            _parts: parts,
            _lists: lists,
            last: Cell::new((ptr::null(), 0)),
            counters: LiftPlaceCounters::new(),
        }
    }

    fn held(&self) -> bool {
        let set = TestSet::of(&self.bodies);
        let mut lift: Lift = zeroed();
        lift.middle = MIDDLE;
        let (met, last) = (&mut Met::new(), &self.last);
        // SAFETY: everything above is live and nothing changes it.
        unsafe { look(&GAME, &self.counters, met, last, &lift, &set.bodies) }
    }
}

/// Runs the check twice on bodies of these shapes. Returns the answer and how often the remembered part gave it.
fn asked_twice(shapes: Vec<(Shape, Part)>, body_flags: u8) -> (bool, u64) {
    let scene = Scene::new(shapes, body_flags);
    let first = scene.held();
    assert_eq!(scene.held(), first);
    (first, scene.counters.again.get())
}

fn held(shapes: Vec<(Shape, Part)>, body_flags: u8) -> bool {
    asked_twice(shapes, body_flags).0
}

#[test]
fn a_part_that_left_the_place_answers_no_more() {
    let mut scene = Scene::new(vec![shape(WOOD, [9, 19, 5], [1; 3])], 0);
    assert!(scene.held());
    scene.shapes[0].corner[2] += 1;
    assert!(!scene.held());
}

#[test]
fn a_part_that_names_another_body_is_asked_for_itself() {
    let far = || shape(WOOD, [100, 100, 100], [1; 3]);
    let mut elsewhere = Body::empty(STAYS);
    let mut scene = Scene::new(vec![far(), far(), far()], 0);
    assert!(!scene.held());
    scene.shapes[1].body.object = &raw mut elsewhere;
    assert!(scene.held());
}

#[test]
fn the_game_finds_the_answer_it_is_given_and_frees_the_whole_set() {
    let bodies: Vec<Body> = (0..5).map(|_| Body::empty(0)).collect();
    for held in [true, false] {
        let set = TestSet::of(&bodies);
        // SAFETY: the set's own nodes, and the statics `give` links in.
        unsafe {
            let root = (*set.bodies.head).parent;
            give(&set.bodies, held);
            // What the game's loop does: the head as the first node is a no, a first body with `STAYS` is a yes.
            let first = (*set.bodies.head).left;
            let says = (*first).is_head == 0 && (*(*first).body.object).flags & STAYS != 0;
            assert_eq!(says, held);
            assert_eq!((*set.bodies.head).parent, root);
        }
    }
}

#[test]
fn a_creation_is_held_by_one_shape_in_the_place_which_answers_the_next_time_too() {
    let beside = || shape(WOOD, [0, 18, 5], [8, 4, 1]);
    let inside = || shape(WOOD, [0, 18, 5], [9, 4, 1]);
    assert_eq!(asked_twice(vec![], 0), (false, 0));
    assert_eq!(asked_twice(vec![beside(), beside()], 0), (false, 0));
    assert_eq!(
        asked_twice(vec![beside(), beside(), inside()], 0),
        (true, 1)
    );
    assert_eq!(asked_twice(vec![inside(), beside()], 0), (true, 1));
}

#[test]
fn touching_on_any_side_does_not_hold() {
    for corner in [
        [7, 19, 5],
        [12, 19, 5],
        [9, 17, 5],
        [9, 22, 5],
        [9, 19, 4],
        [9, 19, 6],
    ] {
        assert!(!held(vec![shape(WOOD, corner, [1; 3])], 0), "{corner:?}");
    }
    for corner in [[8, 18, 5], [11, 21, 5]] {
        assert!(held(vec![shape(WOOD, corner, [1; 3])], 0), "{corner:?}");
    }
}

#[test]
fn a_body_or_a_kind_that_stays_is_a_yes_wherever_it_is() {
    let far = |kind| shape(kind, [100, 100, 100], [1; 3]);
    assert!(!held(vec![far(WOOD)], !STAYS));
    assert_eq!(asked_twice(vec![far(WOOD)], STAYS), (true, 0));
    assert_eq!(asked_twice(vec![far(WOOD), far(FIXED)], 0), (true, 0));
}

#[test]
fn the_body_that_ends_the_walk_with_a_yes_has_the_flag_the_game_reads() {
    // SAFETY: both are statics.
    let body = unsafe { &*YES.0.body.object };
    assert_eq!((YES.0.is_head, body.flags), (0, STAYS));
}

#[test]
fn a_turned_box_goes_where_its_sides_point() {
    // The first side points backwards along the second axis and the third along the third, so the second points along
    // the first.
    let (mut turned_shape, part) = shape(WOOD, [0; 3], [3, 5, 7]);
    turned_shape.first = [0, -1, 0];
    assert_eq!(
        turned(
            &part.sides,
            &turned_shape.third,
            &second(&turned_shape.third, &turned_shape.first),
            &turned_shape.first
        ),
        [5, -3, 7]
    );
}

unsafe extern "C-unwind" fn never(
    _: *const Turned,
    _: *const [i32; 3],
    _: *const Turned,
    _: *const [i32; 3],
) -> c_int {
    0
}

#[test]
fn a_function_that_takes_other_boxes_to_overlap_does_not_hold() {
    assert!(!agree(never) && agree(meet));
}

unsafe extern "C-unwind" fn turn_the_other_way(
    sides: *const [i32; 3],
    room: *mut Turned,
    third: *const [i32; 3],
    second: *const [i32; 3],
    first: *const [i32; 3],
) -> *mut Turned {
    // SAFETY: the lever's own arrays and room.
    unsafe { turn(sides, room, first, second, third) }
}

#[test]
fn a_function_that_turns_boxes_another_way_does_not_hold() {
    assert!(!turn_alike(turn_the_other_way) && turn_alike(turn));
}

#[test]
fn a_box_that_goes_back_from_its_corner_is_seen_in_the_place() {
    let place = [8, 18, 5];
    assert!(!is_clear(place, [13, 22, 6], [-2, -1, -1]));
    assert!(is_clear(place, [13, 22, 6], [-1, -1, -1]));
}
