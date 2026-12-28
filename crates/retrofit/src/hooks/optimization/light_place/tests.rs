use super::*;
use crate::game::creation::Shared;
use crate::hooks::optimization::test_choices::Choices;

/// A body whose transform and vtable answers are set by the tests.
#[repr(C)]
struct TestBody {
    object: BodyObject,
    place: BodyPlace,
    ready: bool,
    leaving: bool,
}

unsafe extern "C-unwind" fn ready(body: *const BodyObject) -> bool {
    // SAFETY: every body in these tests is a `TestBody`.
    unsafe { (*body.cast::<TestBody>()).ready }
}

unsafe extern "C-unwind" fn leaving(body: *const BodyObject) -> bool {
    // SAFETY: as above.
    unsafe { (*body.cast::<TestBody>()).leaving }
}

static TABLE: BodyTable = BodyTable {
    _before: [0; 30],
    ready,
    leaving,
};

fn body(first: u32) -> Box<TestBody> {
    let mut place = [7; 16];
    place[0] = first;
    Box::new(TestBody {
        object: BodyObject { vtable: &TABLE },
        place,
        ready: true,
        leaving: false,
    })
}

/// A lamp and everything it points to, each in its own allocation as in the game.
struct TestLamp {
    lamp: Box<Lamp>,
    part: Box<Shape>,
    kind: Box<Part>,
    effect: Box<Effect>,
}

impl TestLamp {
    fn on(body: &TestBody, cell: i32) -> Self {
        // SAFETY: both are numbers and raw pointers, for which zero bytes are valid.
        let (mut kind, mut part): (Box<Part>, Box<Shape>) =
            unsafe { (Box::new(mem::zeroed()), Box::new(mem::zeroed())) };
        kind.middle = [1, 2, 3];
        (part.corner, part.third, part.first) = ([cell; 3], [cell; 3], [cell; 3]);
        part.part = &*kind;
        part.body = on(body);
        let effect = Box::new(Effect::untold());
        let lamp = Box::new(Lamp {
            _before: [0; _],
            part: &*part,
            _between: [0; _],
            effect: &*effect,
            _then: [0; _],
            fixed: false,
        });
        Self {
            lamp,
            part,
            kind,
            effect,
        }
    }

    /// The place the game would give the effect.
    fn right(&self) -> Place {
        // SAFETY: the test keeps the body alive.
        let place = unsafe { (*body_of(&self.part).cast::<TestBody>()).place };
        answer(&place, &self.part, &self.kind)
    }
}

fn on(body: &TestBody) -> Shared<crate::game::creation::Body> {
    Shared {
        object: (&raw const *body).cast_mut().cast(),
        count: ptr::null_mut(),
    }
}

/// Stands in for the product of the two transforms. Every input affects it.
fn answer(place: &BodyPlace, part: &Shape, kind: &Part) -> Place {
    let body = place
        .iter()
        .fold(0u32, |sum, part| sum.wrapping_mul(31).wrapping_add(*part));
    let seat = [part.corner, part.third, part.first];
    let cell = seat.as_flattened().iter().fold(body, |sum, part| {
        sum.wrapping_mul(31).wrapping_add(*part as u32)
    });
    let all = kind
        .middle
        .iter()
        .fold(cell, |sum, part| sum.wrapping_mul(31).wrapping_add(*part));
    std::array::from_fn(|at| all.wrapping_add(at as u32))
}

thread_local! {
    static COUNTED: LightPlaceCounters = const { LightPlaceCounters::new() };
    static BY_GAME: Cell<u32> = const { Cell::new(0) };
    static ASKED: Cell<u32> = const { Cell::new(0) };
    /// Added to the game's result, in place of an input the lever does not know about.
    static SKEW: Cell<u32> = const { Cell::new(0) };
}

unsafe extern "C-unwind" fn no_walk(_: *mut c_void, _: f32) {
    unreachable!("the tests walk themselves")
}

unsafe extern "C-unwind" fn body_place(
    body: *const BodyObject,
    place: *mut BodyPlace,
) -> *mut BodyPlace {
    ASKED.set(ASKED.get() + 1);
    // SAFETY: every body in these tests is a `TestBody`, and the lever passes room for a transform.
    unsafe { *place = (*body.cast::<TestBody>()).place };
    place
}

unsafe extern "C-unwind" fn lamp_by_game(lamp: *const Lamp, _: f32) {
    BY_GAME.set(BY_GAME.get() + 1);
    // SAFETY: a lamp of these tests, whose effect is not borrowed during a walk.
    unsafe {
        let part = &*(*lamp).part;
        let effect = (*lamp).effect.cast_mut();
        let body = &*body_of(part).cast::<TestBody>();
        if effect.is_null() || ((*lamp).fixed && (!body.ready || body.leaving)) {
            return;
        }
        if (*effect).fixed_to != -1 || (*effect).state & GONE != 0 {
            return;
        }
        let mut place = answer(&body.place, part, &*part.part);
        place[0] = place[0].wrapping_add(SKEW.get());
        (*effect).place = place;
    }
}

const GAME: Game = Game {
    walk: no_walk,
    lamp: lamp_by_game,
    body_place,
};

/// Walks the lamps in order and returns how many of them the game updated.
fn walk(lamps: &mut Lamps, mode: LeverMode, scene: &[TestLamp]) -> u32 {
    let before = BY_GAME.get();
    COUNTED.with(|counters| {
        within(lamps, mode, counters, || {
            for lamp in scene {
                // SAFETY: the lamp is live, and this is the walking thread.
                unsafe { step(&GAME, &*lamp.lamp, 0.0) };
            }
        });
    });
    BY_GAME.get() - before
}

fn counted() -> [u64; 4] {
    COUNTED.with(|counters| {
        [
            counters.lamps.get(),
            counters.left_out.get(),
            counters.equal.get(),
            counters.differed.get(),
        ]
    })
}

/// Lamps on one body, walked until all are known.
fn settled(count: i32) -> (Lamps, Box<TestBody>, Vec<TestLamp>) {
    let body = body(1);
    let scene: Vec<TestLamp> = (0..count).map(|cell| TestLamp::on(&body, cell)).collect();
    let mut lamps = Lamps::default();
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), count as u32);
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), count as u32);
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 0);
    (lamps, body, scene)
}

#[test]
fn lamps_at_rest_are_left_out_and_their_body_is_asked_once_a_walk() {
    let (mut lamps, _body, scene) = settled(20);
    let asked = ASKED.get();
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 0);
    assert_eq!(ASKED.get() - asked, 1);
    assert!(scene.iter().all(|lamp| lamp.effect.place == lamp.right()));
    assert_eq!(counted(), [80, 40, 0, 0]);
}

#[test]
fn a_change_of_anything_the_place_depends_on_has_the_game_work_it_out() {
    let changes: [fn(&mut TestLamp); 5] = [
        |lamp| lamp.part.first[2] += 1,
        |lamp| lamp.part.third[1] += 1,
        |lamp| lamp.part.corner[0] -= 1,
        |lamp| lamp.kind.middle[2] = 9,
        // Something else set another place. The game corrects it in the next frame.
        |lamp| lamp.effect.place[6] ^= 1,
    ];
    for change in changes {
        let (mut lamps, _body, mut scene) = settled(3);
        change(&mut scene[1]);
        assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 1);
        assert!(scene.iter().all(|lamp| lamp.effect.place == lamp.right()));
        assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 0);
    }
}

#[test]
fn another_effect_or_kind_or_body_is_not_taken_for_the_one_known() {
    let (mut lamps, body, mut scene) = settled(3);
    let another = TestLamp::on(&body, 1);
    scene[1].effect = another.effect;
    scene[1].lamp.effect = &*scene[1].effect;
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 1);
    scene[1].kind = another.kind;
    scene[1].part.part = &*scene[1].kind;
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 1);
    let second = self::body(2);
    scene[1].part.body = on(&second);
    // One walk to learn that the body rests, one to store the lamp's result.
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 1);
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 1);
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 0);
    assert_eq!(scene[1].effect.place, scene[1].right());
}

#[test]
fn a_body_that_moves_leaves_its_lamps_to_the_game() {
    let (mut lamps, mut body, scene) = settled(5);
    let body_moves = &raw mut body.place[3];
    for turn in 0..4 {
        // SAFETY: nothing reads the body between walks.
        unsafe { *body_moves = 100 + turn };
        assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 5);
        assert!(scene.iter().all(|lamp| lamp.effect.place == lamp.right()));
    }
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 5);
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 0);
}

type Refusal = fn(&mut TestBody, &mut TestLamp);

#[test]
fn a_lamp_whose_effect_did_not_take_the_place_is_the_games_until_it_does() {
    // Attached to something, gone, or on a building that is not ready or is leaving. In the last two cases the
    // building's transform is not requested until later, so learning takes one walk more.
    let refuse: [(Refusal, u32); 4] = [
        (|_, lamp| lamp.effect.fixed_to = 4, 1),
        (|_, lamp| lamp.effect.state = GONE, 1),
        (
            |body, lamp| (lamp.lamp.fixed, body.ready) = (true, false),
            2,
        ),
        (
            |body, lamp| (lamp.lamp.fixed, body.leaving) = (true, true),
            2,
        ),
    ];
    for (refuse, walks_to_learn) in refuse {
        let mut body = body(1);
        let mut scene = vec![TestLamp::on(&body, 1)];
        scene[0].part.body = on(&body);
        refuse(&mut body, &mut scene[0]);
        scene[0].part.body = on(&body);
        let mut lamps = Lamps::default();
        for _ in 0..4 {
            assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 1);
            assert_eq!(scene[0].effect.place, [0; 7]);
        }
        (body.ready, body.leaving) = (true, false);
        scene[0].part.body = on(&body);
        (scene[0].effect.fixed_to, scene[0].effect.state) = (-1, 0);
        for _ in 0..walks_to_learn {
            assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 1);
            assert_eq!(scene[0].effect.place, scene[0].right());
        }
        assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 0);
    }
}

#[test]
fn a_building_that_is_not_ready_or_is_leaving_is_not_asked_for_its_place() {
    for (ready, leaving) in [(false, false), (true, true)] {
        let mut body = body(1);
        (body.ready, body.leaving) = (ready, leaving);
        let mut scene = vec![TestLamp::on(&body, 1)];
        scene[0].lamp.fixed = true;
        let asked = ASKED.get();
        assert_eq!(walk(&mut Lamps::default(), LeverMode::On, &scene), 1);
        assert_eq!(ASKED.get(), asked);
    }
}

#[test]
fn a_lamp_with_no_effect_or_no_body_yet_is_the_games() {
    let (mut lamps, body, mut scene) = settled(3);
    scene[1].lamp.effect = ptr::null();
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 1);
    scene[1].lamp.effect = &*scene[1].effect;
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 0);
    scene[1].part.body.object = ptr::null_mut();
    let found = COUNTED.with(|counters| {
        let mut found = Found::Passing;
        // Here the game would look the body up, which the tests' version cannot do.
        within(&mut lamps, LeverMode::On, counters, || {
            // SAFETY: a live lamp, during a walk.
            found = unsafe { (*(*WALK.get()).lamps).find(&GAME, &*scene[1].lamp) };
        });
        found
    });
    assert!(matches!(found, Found::Passing));
    drop(body);
}

#[test]
fn check_mode_has_the_game_work_out_every_lamp_and_counts_another_answer() {
    let (mut lamps, _body, scene) = settled(4);
    assert_eq!(walk(&mut lamps, LeverMode::Check, &scene), 4);
    assert_eq!(counted(), [16, 8, 4, 0]);
    SKEW.set(1);
    assert_eq!(walk(&mut lamps, LeverMode::Check, &scene), 4);
    assert_eq!(counted(), [20, 12, 4, 4]);
}

#[test]
fn outside_of_a_walk_every_lamp_is_the_games() {
    let (_lamps, _body, scene) = settled(2);
    let before = BY_GAME.get();
    // SAFETY: a live lamp.
    unsafe { step(&GAME, &*scene[0].lamp, 0.0) };
    assert_eq!(BY_GAME.get() - before, 1);
}

#[test]
fn what_changed_while_the_lever_was_paused_is_worked_out_when_it_goes_on() {
    let (mut lamps, mut body, mut scene) = settled(4);
    // A pause, in which the game updates the lamps on its own. The body moves and so does a lamp on it, then the body
    // moves again, to a place no lamp was updated for.
    body.place[2] = 50;
    scene[2].part.corner[1] += 3;
    scene.iter().for_each(|lamp| {
        // SAFETY: a live lamp.
        unsafe { step(&GAME, &*lamp.lamp, 0.0) };
    });
    body.place[2] = 60;
    for lamp in &mut scene {
        lamp.part.body = on(&body);
    }
    for left_to_the_game in [4, 4, 0] {
        assert_eq!(walk(&mut lamps, LeverMode::On, &scene), left_to_the_game);
        assert!(scene.iter().all(|lamp| lamp.effect.place == lamp.right()));
    }
}

#[test]
fn lamps_that_come_and_go_are_found_and_many_are_learned_anew() {
    let (mut lamps, body, mut scene) = settled(40);
    scene.remove(7);
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 0);
    scene.insert(20, TestLamp::on(&body, 99));
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 1);
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 0);
    scene.reverse();
    // Every lamp is still found, but out of turn, so the next walks learn the new order.
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 0);
    assert_eq!(lamps.known.len(), 0);
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 40);
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 40);
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 0);
    assert_eq!(lamps.known.len(), 40);
}

#[test]
fn an_order_all_of_which_is_another_is_learned_anew() {
    let (mut lamps, _body, mut scene) = settled(40);
    scene.reverse();
    for left_to_the_game in [0, 40, 40, 0] {
        assert_eq!(walk(&mut lamps, LeverMode::On, &scene), left_to_the_game);
    }
    assert_eq!(walk(&mut lamps, LeverMode::On, &scene), 0);
}

#[test]
fn what_is_kept_for_gone_lamps_is_dropped() {
    let (mut lamps, _body, mut scene) = settled(200);
    scene.truncate(10);
    walk(&mut lamps, LeverMode::On, &scene);
    assert_eq!((lamps.known.len(), lamps.bodies.len()), (0, 0));
    let mut worlds = Vec::new();
    for world in 1..=WORLDS_KEPT + 1 {
        lamps_of(&mut worlds, ptr::without_provenance_mut(world)).walk = world as u64;
    }
    assert_eq!(worlds.len(), 1);
    assert_eq!(
        lamps_of(&mut worlds, ptr::without_provenance_mut(WORLDS_KEPT + 1)).walk,
        WORLDS_KEPT as u64 + 1
    );
}

#[test]
fn a_walk_that_unwinds_ends_all_the_same() {
    let mut lamps = Lamps::default();
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        COUNTED.with(|counters| {
            within(&mut lamps, LeverMode::On, counters, || {
                panic!("the game throws")
            });
        });
    }));
    assert!(unwound.is_err());
    assert!(WALK.get().is_null());
}

#[test]
fn over_many_random_changes_every_light_is_where_the_game_would_have_it() {
    let mut choices = Choices::new(0x9e37_79b9_7f4a_7c15);
    let mut random = |below| choices.below(below);
    let mut bodies: Vec<Box<TestBody>> = (0..4).map(body).collect();
    let mut scene: Vec<TestLamp> = (0..60)
        .map(|at| TestLamp::on(&bodies[at % 4], at as i32))
        .collect();
    let mut lamps = Lamps::default();
    let mut by_game = 0;
    for _ in 0..4000 {
        for _ in 0..random(3) {
            let at = random(scene.len());
            match random(7) {
                0 => bodies[random(4)].place[random(16)] = random(3) as u32,
                1 => {
                    let part = &mut scene[at].part;
                    let axis = [&mut part.corner, &mut part.third, &mut part.first];
                    axis[random(3)][random(3)] = random(3) as i32;
                }
                2 => scene[at].kind.middle[random(3)] = random(3) as u32,
                3 => scene[at].part.body = on(&bodies[random(4)]),
                4 => scene[at] = TestLamp::on(&bodies[random(4)], random(5) as i32),
                5 => scene.swap(at, 0),
                _ => scene[at].effect.place[random(7)] = random(3) as u32,
            }
        }
        by_game += walk(&mut lamps, LeverMode::On, &scene);
        for lamp in &scene {
            assert_eq!(lamp.effect.place, lamp.right());
        }
    }
    assert!((1000..200_000).contains(&by_game), "{by_game}");
}
