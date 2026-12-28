use std::ffi::c_int;
use std::ptr;

use super::proof::agree;
use super::*;
use crate::game::creation::{Kind, Part};

const WOOD: Kind = [1, 0];
const FIXED: Kind = [2, 0];

/// With this middle, the space above the lift covers blocks 8 to 12, 18 to 22 and 5 to 6.
const MIDDLE: [i32; 3] = [10, 20, 5];

/// Stands in for the game's function: the flags depend on the kind and on the body the shape names.
unsafe extern "C-unwind" fn flags(shape: *const Shape, room: *mut u8) -> *const u8 {
    // SAFETY: a shape and room of these tests.
    unsafe {
        let fixed = (*(*shape).part).kind == FIXED;
        *room = if fixed { STAYS } else { 0 };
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
    let mut shape: Shape = zeroed();
    // SAFETY: the lever's own arrays and room.
    unsafe {
        (shape.third, shape.first) = (*third, *first);
        *room = Turned::plain(turned(&*sides, &*second, &shape));
    }
    room
}

/// Stands in for the game's overlap test: two boxes overlap if they share a block on every axis.
unsafe extern "C-unwind" fn meet(
    _: *const Turned,
    place: *const [i32; 3],
    other: *const Turned,
    corner: *const [i32; 3],
) -> c_int {
    // SAFETY: the lever's own arrays.
    let clear = unsafe { is_clear(*place, *corner, (*other).sides) };
    if clear { 0 } else { OVERLAP }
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

/// Asks twice whether the lift holds bodies of these shapes, one body each, and says how often the last part answered. The
/// set's tree goes to the right only.
fn asked_twice(shapes: Vec<(Shape, Part)>, body_flags: u8) -> (bool, u64) {
    thread_local!(static LAST: Cell<Place> = const { Cell::new((ptr::null(), 0)) });
    let (mut shapes, parts): (Vec<Shape>, Vec<Part>) = shapes.into_iter().unzip();
    for (shape, part) in shapes.iter_mut().zip(&parts) {
        shape.part = part;
    }
    let lists: Vec<[Shared<Shape>; 1]> = shapes
        .iter_mut()
        .map(|shape| {
            [Shared {
                object: &raw mut *shape,
                count: ptr::null_mut(),
            }]
        })
        .collect();
    let mut held: Vec<Body> = lists
        .iter()
        .map(|list| {
            let mut body: Body = zeroed();
            body.flags = body_flags;
            (body.first, body.end) = (list.as_ptr_range().start, list.as_ptr_range().end);
            body
        })
        .collect();
    let mut nodes: Vec<Node> = (0..=held.len()).map(|_| zeroed()).collect();
    let at = nodes.as_mut_ptr();
    let count = held.len();
    for number in 0..=count {
        // SAFETY: the nodes' own places, the head at 0.
        unsafe {
            let node = at.add(number);
            (*node).left = at;
            (*node).right = at.add((number + 1) % (count + 1));
            (*node).parent = at.add(number.saturating_sub(1));
            if number > 0 {
                (*node).body.object = &raw mut held[number - 1];
            }
        }
    }
    // SAFETY: as above.
    unsafe {
        (*at).is_head = 1;
        (*at).left = at.add(usize::from(count > 0));
    }
    let bodies = Bodies { head: at, count };
    let mut lift: Lift = zeroed();
    lift.middle = MIDDLE;
    let counters = LiftPlaceCounters::new();
    let mut met = Met::new();
    // SAFETY: everything above lives and nothing changes it.
    let mut ask = || unsafe { look(&GAME, &counters, &mut met, &LAST, &lift, &bodies) };
    let first = ask();
    assert_eq!(ask(), first);
    (first, counters.again.get())
}

fn held(shapes: Vec<(Shape, Part)>, body_flags: u8) -> bool {
    asked_twice(shapes, body_flags).0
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
        turned(&part.sides, &second(&turned_shape), &turned_shape),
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

#[test]
fn a_box_that_goes_back_from_its_corner_is_seen_in_the_place() {
    let place = [8, 18, 5];
    assert!(!is_clear(place, [13, 22, 6], [-2, -1, -1]));
    assert!(is_clear(place, [13, 22, 6], [-1, -1, -1]));
}
