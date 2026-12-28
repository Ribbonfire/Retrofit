use std::cell::Cell;

use super::*;
use crate::game::creation::{Body, Kind, Part};
use crate::hooks::optimization::kinds::KINDS;

const WOOD: Kind = [1, 0];
const STEEL: Kind = [2, 0];
const FIXED: Kind = [3, 0];
/// Shares a slot in `Met` with `WOOD`.
const AS_WOOD: Kind = [1 + KINDS as u64, 0];

thread_local! {
    static ASKED: Cell<usize> = const { Cell::new(0) };
}

/// Stands in for the game's function: the flags depend on the kind. One more bit is always set, as it may be in the
/// game.
unsafe extern "C-unwind" fn flags(shape: *const Shape, room: *mut u8) -> *const u8 {
    ASKED.set(ASKED.get() + 1);
    // SAFETY: a shape and room of these tests.
    unsafe {
        let fixed = (*(*shape).part).kind == FIXED;
        *room = 1 << 4 | if fixed { NOT_WELDABLE } else { 0 };
        room
    }
}

fn zeroed<T>() -> T {
    // SAFETY: used only for the game's structs of numbers and pointers, for which zero is valid.
    unsafe { mem::zeroed() }
}

/// A body with one shape for each kind given.
struct Scene {
    _body: Box<Body>,
    shapes: Vec<Shape>,
    parts: Vec<Part>,
    list: Vec<Shared<Shape>>,
}

impl Scene {
    fn new(kinds: &[Kind]) -> Self {
        let parts: Vec<Part> = kinds
            .iter()
            .map(|&kind| {
                let mut part: Part = zeroed();
                part.kind = kind;
                part
            })
            .collect();
        let mut body: Box<Body> = Box::new(zeroed());
        let mut shapes: Vec<Shape> = parts
            .iter()
            .map(|part| {
                let mut shape: Shape = zeroed();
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
            _body: body,
            shapes,
            parts,
            list,
        }
    }

    /// Loops over the body as the tool does. Returns whether it can be welded and how often the game's function was
    /// called.
    fn gone_through(
        &self,
        walk: &mut Walk,
        mode: LeverMode,
        counters: &WeldAimCounters,
    ) -> (bool, usize) {
        ASKED.set(0);
        let weldable = self.list.iter().all(|shape| {
            let mut room = 0;
            // SAFETY: the scene's shapes are live and nothing changes them.
            unsafe {
                let answer = walk.answer(flags, mode, counters, shape.object, &mut room);
                assert!(ptr::eq(answer, &raw const room));
                *answer & NOT_WELDABLE == 0
            }
        });
        (weldable, ASKED.get())
    }
}

#[test]
fn one_part_of_each_kind_answers_for_the_body() {
    let (mut walk, counters) = (Walk::new(), WeldAimCounters::new());
    let scene = Scene::new(&[STEEL, WOOD, WOOD, STEEL, WOOD]);
    assert_eq!(
        scene.gone_through(&mut walk, LeverMode::On, &counters),
        (true, 2)
    );
    assert_eq!(
        (
            counters.bodies.get(),
            counters.parts.get(),
            counters.kinds.get()
        ),
        (1, 5, 2)
    );
}

#[test]
fn one_part_that_cannot_be_welded_stops_the_tool_wherever_it_is() {
    for kinds in [
        &[FIXED, WOOD, WOOD][..],
        &[WOOD, FIXED, WOOD],
        &[WOOD, WOOD, FIXED],
        &[FIXED],
    ] {
        let (mut walk, counters) = (Walk::new(), WeldAimCounters::new());
        let scene = Scene::new(kinds);
        // Twice, as the tool does it again in the next frame.
        for _ in 0..2 {
            assert!(!scene.gone_through(&mut walk, LeverMode::On, &counters).0);
        }
        assert_eq!((counters.bodies.get(), counters.others.get()), (2, 0));
    }
}

#[test]
fn bodies_one_after_another_and_the_same_again_are_each_asked_anew() {
    let (mut walk, counters) = (Walk::new(), WeldAimCounters::new());
    let (first, second) = (Scene::new(&[WOOD, WOOD]), Scene::new(&[STEEL]));
    let fixed = Scene::new(&[WOOD, FIXED]);
    for (scene, weldable) in [
        (&first, true),
        (&second, true),
        (&fixed, false),
        (&first, true),
        (&first, true),
    ] {
        assert_eq!(
            scene.gone_through(&mut walk, LeverMode::On, &counters).0,
            weldable
        );
    }
    assert_eq!((counters.bodies.get(), counters.others.get()), (5, 0));
}

#[test]
fn a_kind_pushed_out_by_another_is_asked_again_and_none_is_missed() {
    let (mut walk, counters) = (Walk::new(), WeldAimCounters::new());
    let scene = Scene::new(&[WOOD, AS_WOOD, WOOD, FIXED]);
    assert_eq!(
        scene.gone_through(&mut walk, LeverMode::On, &counters),
        (false, 4)
    );
}

#[test]
fn a_list_with_a_part_of_another_body_is_left_to_the_game() {
    for (last, weldable) in [(STEEL, true), (FIXED, false)] {
        let (mut walk, counters) = (Walk::new(), WeldAimCounters::new());
        let mut scene = Scene::new(&[WOOD, WOOD, last]);
        scene.shapes[2].body.object = ptr::null_mut();
        assert_eq!(
            scene.gone_through(&mut walk, LeverMode::On, &counters).0,
            weldable
        );
        assert_eq!((counters.bodies.get(), counters.others.get()), (0, 3));
    }
}

#[test]
fn a_part_that_is_not_the_first_of_its_body_is_the_game_s_to_answer() {
    let (mut walk, counters) = (Walk::new(), WeldAimCounters::new());
    let scene = Scene::new(&[WOOD, FIXED]);
    let mut room = 0;
    // SAFETY: the scene's shapes are live.
    let answer = unsafe {
        *walk.answer(
            flags,
            LeverMode::On,
            &counters,
            scene.list[1].object,
            &mut room,
        )
    };
    assert_eq!(answer, 1 << 4 | NOT_WELDABLE);
    assert_eq!(counters.others.get(), 1);
}

#[test]
fn a_body_the_lever_went_off_in_is_not_gone_on_with_when_it_is_on_again() {
    let (mut walk, counters) = (Walk::new(), WeldAimCounters::new());
    let mut scene = Scene::new(&[WOOD, WOOD]);
    let mut asked = |number: usize, mode, scene: &Scene| {
        let mut room = 0;
        // SAFETY: the scene's shapes are live.
        unsafe { *walk.answer(flags, mode, &counters, scene.list[number].object, &mut room) }
    };
    assert_eq!(asked(0, LeverMode::On, &scene), 0);
    assert_eq!(asked(0, LeverMode::Off, &scene), 1 << 4);
    scene.parts[1].kind = FIXED;
    assert_eq!(asked(1, LeverMode::On, &scene), 1 << 4 | NOT_WELDABLE);
}

#[test]
fn check_mode_gives_the_game_s_answers_and_compares() {
    let (mut walk, counters) = (Walk::new(), WeldAimCounters::new());
    for (kinds, weldable, asked) in [
        (&[WOOD, WOOD, STEEL][..], true, 3 + 2),
        (&[WOOD, FIXED, WOOD], false, 2 + 2),
        (&[FIXED], false, 1 + 1),
    ] {
        assert_eq!(
            Scene::new(kinds).gone_through(&mut walk, LeverMode::Check, &counters),
            (weldable, asked)
        );
    }
    assert_eq!((counters.equal.get(), counters.differed.get()), (3, 0));
}

#[test]
fn check_mode_counts_an_answer_that_is_not_the_game_s() {
    /// Gives a different answer on every call.
    unsafe extern "C-unwind" fn fickle(_: *const Shape, room: *mut u8) -> *const u8 {
        ASKED.set(ASKED.get() + 1);
        // SAFETY: the test's own room.
        unsafe {
            *room = if ASKED.get().is_multiple_of(2) {
                NOT_WELDABLE
            } else {
                0
            };
            room
        }
    }
    let (mut walk, counters) = (Walk::new(), WeldAimCounters::new());
    let scene = Scene::new(&[WOOD]);
    let mut room = 0;
    ASKED.set(0);
    // SAFETY: the scene's shape is live.
    unsafe {
        walk.answer(
            fickle,
            LeverMode::Check,
            &counters,
            scene.list[0].object,
            &mut room,
        )
    };
    assert_eq!((counters.equal.get(), counters.differed.get()), (0, 1));
}

#[test]
fn it_finds_what_the_game_finds_in_bodies_of_all_kinds() {
    // xorshift with a fixed seed, so every run is the same.
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = |below: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % below
    };
    let (mut on, mut check) = (Walk::new(), Walk::new());
    let counters = WeldAimCounters::new();
    for _ in 0..2000 {
        let kinds: Vec<Kind> = (0..=next(80))
            .map(|_| match next(60) {
                0 => FIXED,
                1 => AS_WOOD,
                number => [1 + number % 5 * 7, number % 3],
            })
            .collect();
        let game_s = !kinds.contains(&FIXED);
        let scene = Scene::new(&kinds);
        assert_eq!(
            scene.gone_through(&mut on, LeverMode::On, &counters).0,
            game_s
        );
        assert_eq!(
            scene
                .gone_through(&mut check, LeverMode::Check, &counters)
                .0,
            game_s
        );
    }
    assert_eq!((counters.equal.get(), counters.differed.get()), (2000, 0));
}
