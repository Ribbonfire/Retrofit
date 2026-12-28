use std::ffi::c_void;
use std::ptr;

use super::*;
use crate::game::creation::{Kind, Part};
use crate::hooks::optimization::kinds::KINDS;

/// Stands in for the game's function: the flags depend on the kind.
unsafe extern "C-unwind" fn flags(shape: *const Shape, room: *mut u8) -> *const u8 {
    // SAFETY: a shape and room of these tests.
    unsafe {
        *room = if (*(*shape).part).kind == HEAVY {
            NOT_LIFTABLE
        } else {
            0
        };
        room
    }
}

const WOOD: Kind = [1, 0];
const STEEL: Kind = [2, 0];
const HEAVY: Kind = [3, 0];
/// Shares a slot in `Met` with `WOOD`.
const AS_WOOD: Kind = [1 + KINDS as u64, 0];

/// A body with one shape for each kind given.
struct Scene {
    body: Box<Body>,
    shapes: Vec<Shape>,
    _parts: Vec<Part>,
    _list: Vec<Shared<Shape>>,
}

impl Scene {
    fn new(kinds: &[Kind]) -> Self {
        let parts: Vec<Part> = kinds
            .iter()
            .map(|&kind| {
                // SAFETY: bytes and numbers, for which zero is valid.
                let mut part: Part = unsafe { mem::zeroed() };
                part.kind = kind;
                part
            })
            .collect();
        // SAFETY: bytes and pointers, for which zero is valid.
        let mut body: Box<Body> = Box::new(unsafe { mem::zeroed() });
        let mut shapes: Vec<Shape> = parts
            .iter()
            .map(|part| {
                // SAFETY: as above.
                let mut shape: Shape = unsafe { mem::zeroed() };
                shape.part = part;
                shape.body.object = &raw mut *body;
                shape
            })
            .collect();
        let list: Vec<_> = shapes
            .iter_mut()
            .map(|shape| Shared {
                object: &raw mut *shape,
                count: ptr::null_mut(),
            })
            .collect();
        (body.first, body.end) = (list.as_ptr_range().start, list.as_ptr_range().end);
        Self {
            body,
            shapes,
            _parts: parts,
            _list: list,
        }
    }

    /// The kinds in the list the script would get.
    fn asked(&mut self, mode: LeverMode, counters: &LiftAimCounters) -> Vec<Kind> {
        let mut short = Short::new();
        let mut found = Shared {
            object: &raw mut *self.body,
            count: 0x77 as *mut c_void,
        };
        // SAFETY: the scene's body is live, and `short` outlives the reads below.
        unsafe {
            shorten(flags, mode, counters, &mut short, &mut found);
            assert_eq!(found.count as usize, 0x77);
            (*found.object)
                .shapes()
                .iter()
                .map(|shape| (*(*shape.object).part).kind)
                .collect()
        }
    }
}

#[test]
fn the_list_has_one_of_each_kind_in_the_order_they_come() {
    let counters = LiftAimCounters::new();
    let mut scene = Scene::new(&[STEEL, WOOD, WOOD, STEEL, HEAVY, WOOD]);
    assert_eq!(scene.asked(LeverMode::On, &counters), [STEEL, WOOD, HEAVY]);
    assert_eq!((counters.parts.get(), counters.kinds.get()), (6, 3));
}

#[test]
fn a_kind_pushed_out_by_another_comes_again_and_none_is_lost() {
    let counters = LiftAimCounters::new();
    let mut scene = Scene::new(&[WOOD, AS_WOOD, WOOD, WOOD]);
    assert_eq!(scene.asked(LeverMode::On, &counters), [WOOD, AS_WOOD, WOOD]);
}

#[test]
fn a_body_with_a_shape_of_another_is_left_alone() {
    let counters = LiftAimCounters::new();
    let mut scene = Scene::new(&[WOOD, WOOD, STEEL]);
    scene.shapes[1].body.object = ptr::null_mut();
    assert_eq!(scene.asked(LeverMode::On, &counters), [WOOD, WOOD, STEEL]);
    assert_eq!((counters.others.get(), counters.parts.get()), (1, 0));
}

#[test]
fn an_empty_body_gives_an_empty_list() {
    let counters = LiftAimCounters::new();
    assert!(Scene::new(&[]).asked(LeverMode::On, &counters).is_empty());
}

#[test]
fn check_mode_gives_the_whole_list_and_compares_the_answers() {
    let counters = LiftAimCounters::new();
    let kinds = [WOOD, WOOD, HEAVY];
    assert_eq!(Scene::new(&kinds).asked(LeverMode::Check, &counters), kinds);
    assert_eq!(
        Scene::new(&kinds[..2]).asked(LeverMode::Check, &counters),
        kinds[..2]
    );
    assert_eq!((counters.equal.get(), counters.differed.get()), (2, 0));
}

/// Gives two parts of one kind different flags, which the game's function never does.
unsafe extern "C-unwind" fn fickle(shape: *const Shape, room: *mut u8) -> *const u8 {
    // SAFETY: a shape of these tests, whose body has a list, and room.
    unsafe {
        let list = (*(*(*shape).body.object).first).object;
        *room = if ptr::eq(shape, list) {
            0
        } else {
            NOT_LIFTABLE
        };
        room
    }
}

#[test]
fn check_mode_counts_an_answer_that_is_not_the_game_s() {
    let counters = LiftAimCounters::new();
    let mut scene = Scene::new(&[WOOD, WOOD]);
    let (mut short, mut found) = (
        Short::new(),
        Shared {
            object: &raw mut *scene.body,
            count: ptr::null_mut(),
        },
    );
    // SAFETY: the scene's body is live.
    unsafe {
        shorten(fickle, LeverMode::Check, &counters, &mut short, &mut found);
    }
    assert_eq!((counters.equal.get(), counters.differed.get()), (0, 1));
}

#[test]
fn only_the_lift_s_own_loops_are_answered() {
    let loops = [118, 135];
    assert!(is_loop(&loops, c"$GAME_DATA/Scripts/game/Lift.lua", 118));
    assert!(is_loop(&loops, c"@$GAME_DATA/Scripts/game/Lift.lua", 135));
    assert!(!is_loop(&loops, c"$GAME_DATA/Scripts/game/Lift.lua", 119));
    assert!(!is_loop(
        &loops,
        c"$CONTENT_DATA/Scripts/game/Lift.lua",
        118
    ));
}

#[test]
fn a_script_with_other_lines_has_no_loop() {
    assert!(loops_in("for _, shape in ipairs( body:getShapes() ) do\nend\n").is_empty());
}

#[test]
#[ignore = "needs the game: RETROFIT_GAME_DIR=<its folder>"]
fn the_game_s_script_has_the_two_loops() {
    let folder = std::env::var("RETROFIT_GAME_DIR").expect("RETROFIT_GAME_DIR");
    let script = std::fs::read_to_string(Path::new(&folder).join(SCRIPT_FILE)).expect("read");
    assert_eq!(loops_in(&script).len(), 2);
}
