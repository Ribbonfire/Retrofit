use std::cell::Cell;
use std::ffi::c_void;
use std::ptr;
use std::thread;

use super::*;
use crate::game::bullet::contact::test_proxies::{CHARACTER_VTABLE, TestProxy, WATER_VTABLE};
use crate::game::bullet::convex::test_algorithms::{self, TestAlgorithm};
use crate::game::bullet::islands::test_objects::body_with_flags;
use crate::game::bullet::islands::{self, CollisionObject, NO_CONTACT_RESPONSE};

const INFO: *const c_void = 0x1100 as *const c_void;
const RESULT: *mut c_void = 0x2200 as *mut c_void;
const OTHER_TRIGGER_VTABLE: usize = 0x7172_d338;

/// What the fake narrowphase leaves in the manifold it is given: one more point, none, or what it held.
#[derive(Clone, Copy)]
enum Narrowphase {
    AddsPoint,
    Empties,
    LeavesPoints,
}

/// The arguments the fake narrowphase saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seen {
    algorithm: *mut ConvexAlgorithm,
    wrappers: [*const ObjectWrapper; 2],
    info: *const c_void,
    result: *mut c_void,
}

thread_local! {
    static NARROWPHASE: Cell<Narrowphase> = const { Cell::new(Narrowphase::AddsPoint) };
    static SEEN: Cell<Vec<Seen>> = const { Cell::new(Vec::new()) };
}

// The game's processCollision as the tests see it: it records its arguments and changes the points of the manifold
// filled by the algorithm it is given.
unsafe extern "C-unwind" fn fake_process(
    algorithm: *mut ConvexAlgorithm,
    wrapper0: *const ObjectWrapper,
    wrapper1: *const ObjectWrapper,
    info: *const c_void,
    result: *mut c_void,
) {
    let mut seen = SEEN.take();
    seen.push(Seen {
        algorithm,
        wrappers: [wrapper0, wrapper1],
        info,
        result,
    });
    SEEN.set(seen);
    // SAFETY: the test algorithm the lever passed on, live for the test.
    let manifold = unsafe { test_algorithms::manifold_of(algorithm) };
    if manifold.is_null() {
        return;
    }
    // SAFETY: the test algorithm's manifold, live with it.
    unsafe {
        match NARROWPHASE.get() {
            Narrowphase::AddsPoint => {
                (*manifold).set_point_count(islands::point_count(manifold) + 1)
            }
            Narrowphase::Empties => (*manifold).set_point_count(0),
            Narrowphase::LeavesPoints => {}
        }
    }
}

fn seen() -> Vec<Seen> {
    SEEN.take()
}

fn narrowphase(does: Narrowphase) {
    NARROWPHASE.set(does);
}

/// The test objects, each no-response one with its proxy.
struct Bodies {
    creation: CollisionObject,
    water: CollisionObject,
    character: CollisionObject,
    other_trigger: CollisionObject,
    _proxies: [Box<TestProxy>; 3],
}

impl Bodies {
    fn new() -> Self {
        let proxies = [WATER_VTABLE, CHARACTER_VTABLE, OTHER_TRIGGER_VTABLE]
            .map(|vtable| Box::new(TestProxy::with_vtable(vtable)));
        let no_response = |proxy: &TestProxy| {
            let mut object = body_with_flags(NO_CONTACT_RESPONSE);
            object.set_user_pointer(proxy.pointer());
            object
        };
        Self {
            creation: body_with_flags(0),
            water: no_response(&proxies[0]),
            character: no_response(&proxies[1]),
            other_trigger: no_response(&proxies[2]),
            _proxies: proxies,
        }
    }
}

fn pair(algorithm: &TestAlgorithm, a: &ObjectWrapper, b: &ObjectWrapper) -> Pair {
    Pair {
        algorithm: algorithm.pointer(),
        wrappers: [ptr::from_ref(a), ptr::from_ref(b)],
        info: INFO,
        result: RESULT,
    }
}

fn lever(mode: LeverMode, counters: &TriggerPairCounters, flush_every: u32) -> Lever<'_> {
    Lever {
        process: fake_process,
        water_vtable: WATER_VTABLE,
        mode,
        counters,
        flush_every,
    }
}

fn run(lever: &Lever<'_>, call: Pair, tally: &mut Tally) {
    // SAFETY: the test's live algorithm, manifold, wrappers and proxies.
    unsafe { lever.run(call, tally) }
}

#[test]
fn on_keeps_a_part_s_point_against_the_water_whichever_side_the_water_is() {
    let bodies = Bodies::new();
    let compound = ObjectWrapper::over(&bodies.creation);
    let part = ObjectWrapper::part_of(&bodies.creation, &compound);
    let water = ObjectWrapper::over(&bodies.water);
    let algorithm = TestAlgorithm::with_manifold(true, 1);
    let counters = TriggerPairCounters::new();
    let lever = lever(LeverMode::On, &counters, 1);
    let mut tally = Tally::default();
    run(&lever, pair(&algorithm, &water, &part), &mut tally);
    run(&lever, pair(&algorithm, &part, &water), &mut tally);
    assert_eq!(seen(), []);
    assert_eq!(algorithm.points(), 1);
    assert_eq!(counters.kept.get(), 2);
    assert_eq!(counters.to_game.get(), 0);
}

#[test]
fn on_keeps_a_part_s_point_against_the_water_as_a_part_of_its_own_compound() {
    let bodies = Bodies::new();
    let compound = ObjectWrapper::over(&bodies.creation);
    let part = ObjectWrapper::part_of(&bodies.creation, &compound);
    let water_compound = ObjectWrapper::over(&bodies.water);
    let water_part = ObjectWrapper::part_of(&bodies.water, &water_compound);
    let algorithm = TestAlgorithm::with_manifold(true, 1);
    let counters = TriggerPairCounters::new();
    let lever = lever(LeverMode::On, &counters, 1);
    let mut tally = Tally::default();
    run(&lever, pair(&algorithm, &water_part, &part), &mut tally);
    run(&lever, pair(&algorithm, &part, &water_part), &mut tally);
    assert_eq!(seen(), []);
    assert_eq!((counters.kept.get(), counters.to_game.get()), (2, 0));
}

#[test]
fn every_call_the_point_does_not_decide_reaches_the_game_with_its_arguments() {
    let bodies = Bodies::new();
    let compound = ObjectWrapper::over(&bodies.creation);
    let part = ObjectWrapper::part_of(&bodies.creation, &compound);
    let water_compound = ObjectWrapper::over(&bodies.water);
    let water_part = ObjectWrapper::part_of(&bodies.water, &water_compound);
    let water = ObjectWrapper::over(&bodies.water);
    let character = ObjectWrapper::over(&bodies.character);
    let other_trigger = ObjectWrapper::over(&bodies.other_trigger);
    let body = ObjectWrapper::over(&bodies.creation);
    // Each case runs in all three modes on one algorithm, so the game's call must leave its points unchanged.
    narrowphase(Narrowphase::LeavesPoints);
    // (algorithm, first, second, why the game handles the call)
    let cases = [
        (
            TestAlgorithm::new(),
            &part,
            &water,
            "a new pair, no manifold yet",
        ),
        (
            TestAlgorithm::with_manifold(true, 0),
            &part,
            &water,
            "the refresh emptied it",
        ),
        (
            TestAlgorithm::with_manifold(false, 2),
            &water,
            &part,
            "a mesh's shared manifold",
        ),
        (
            TestAlgorithm::with_manifold(true, 2),
            &body,
            &water,
            "a body paired directly",
        ),
        (
            TestAlgorithm::with_manifold(true, 2),
            &water_part,
            &body,
            "the water as a part, the body paired directly",
        ),
        (
            TestAlgorithm::with_manifold(true, 2),
            &character,
            &part,
            "a character",
        ),
        (
            TestAlgorithm::with_manifold(true, 2),
            &part,
            &other_trigger,
            "another area trigger",
        ),
        (
            TestAlgorithm::with_manifold(true, 2),
            &water,
            &water_part,
            "two no-response objects",
        ),
        (
            TestAlgorithm::with_manifold(true, 2),
            &water_part,
            &water,
            "two no-response objects, the part first",
        ),
        (
            TestAlgorithm::with_manifold(true, 2),
            &part,
            &body,
            "no trigger",
        ),
    ];
    for (algorithm, first, second, why) in &cases {
        for mode in [LeverMode::On, LeverMode::Off, LeverMode::Check] {
            let counters = TriggerPairCounters::new();
            let lever = lever(mode, &counters, 1);
            let call = pair(algorithm, first, second);
            run(&lever, call, &mut Tally::default());
            assert_eq!(
                seen(),
                [Seen {
                    algorithm: call.algorithm,
                    wrappers: call.wrappers,
                    info: INFO,
                    result: RESULT,
                }],
                "{why}, {mode:?}"
            );
            assert_eq!(counters.kept.get(), 0, "{why}, {mode:?}");
            assert_eq!(counters.checked.get(), 0, "{why}, {mode:?}");
            assert_eq!(counters.to_game.get(), 1, "{why}, {mode:?}");
        }
    }
}

#[test]
fn a_water_object_without_a_proxy_is_not_taken_for_the_water() {
    let bare = body_with_flags(NO_CONTACT_RESPONSE);
    let creation = body_with_flags(0);
    let compound = ObjectWrapper::over(&creation);
    let part = ObjectWrapper::part_of(&creation, &compound);
    let no_proxy = ObjectWrapper::over(&bare);
    let algorithm = TestAlgorithm::with_manifold(true, 1);
    let counters = TriggerPairCounters::new();
    run(
        &lever(LeverMode::On, &counters, 1),
        pair(&algorithm, &part, &no_proxy),
        &mut Tally::default(),
    );
    assert_eq!(seen().len(), 1);
    assert_eq!((counters.kept.get(), counters.to_game.get()), (0, 1));
}

#[test]
fn off_passes_a_part_s_kept_point_to_the_game_too() {
    let bodies = Bodies::new();
    let compound = ObjectWrapper::over(&bodies.creation);
    let part = ObjectWrapper::part_of(&bodies.creation, &compound);
    let water = ObjectWrapper::over(&bodies.water);
    let algorithm = TestAlgorithm::with_manifold(true, 1);
    narrowphase(Narrowphase::AddsPoint);
    let counters = TriggerPairCounters::new();
    run(
        &lever(LeverMode::Off, &counters, 1),
        pair(&algorithm, &part, &water),
        &mut Tally::default(),
    );
    assert_eq!(seen().len(), 1);
    assert_eq!(algorithm.points(), 2);
    assert_eq!((counters.kept.get(), counters.to_game.get()), (0, 1));
}

#[test]
fn check_runs_the_game_on_each_call_it_would_keep_and_counts_those_left_without_a_point() {
    let bodies = Bodies::new();
    let compound = ObjectWrapper::over(&bodies.creation);
    let part = ObjectWrapper::part_of(&bodies.creation, &compound);
    let water = ObjectWrapper::over(&bodies.water);
    let counters = TriggerPairCounters::new();
    let lever = lever(LeverMode::Check, &counters, 1);
    let algorithm = TestAlgorithm::with_manifold(true, 1);
    narrowphase(Narrowphase::AddsPoint);
    run(
        &lever,
        pair(&algorithm, &part, &water),
        &mut Tally::default(),
    );
    assert_eq!(algorithm.points(), 2);
    assert_eq!((counters.checked.get(), counters.emptied.get()), (1, 0));
    narrowphase(Narrowphase::Empties);
    run(
        &lever,
        pair(&algorithm, &water, &part),
        &mut Tally::default(),
    );
    assert_eq!(algorithm.points(), 0);
    assert_eq!((counters.checked.get(), counters.emptied.get()), (2, 1));
    // Now empty, so the lever would pass the call on: it runs, is counted as passed, and is not compared.
    narrowphase(Narrowphase::AddsPoint);
    run(
        &lever,
        pair(&algorithm, &part, &water),
        &mut Tally::default(),
    );
    assert_eq!(seen().len(), 3);
    assert_eq!((counters.checked.get(), counters.emptied.get()), (2, 1));
    assert_eq!((counters.kept.get(), counters.to_game.get()), (0, 1));
}

#[test]
fn the_shared_counters_get_a_thread_s_calls_only_every_flush_every_calls() {
    let bodies = Bodies::new();
    let compound = ObjectWrapper::over(&bodies.creation);
    let part = ObjectWrapper::part_of(&bodies.creation, &compound);
    let water = ObjectWrapper::over(&bodies.water);
    let kept = TestAlgorithm::with_manifold(true, 1);
    let fresh = TestAlgorithm::new();
    let counters = TriggerPairCounters::new();
    let lever = lever(LeverMode::On, &counters, 3);
    let mut tally = Tally::default();
    run(&lever, pair(&kept, &part, &water), &mut tally);
    run(&lever, pair(&fresh, &part, &water), &mut tally);
    assert_eq!((counters.kept.get(), counters.to_game.get()), (0, 0));
    run(&lever, pair(&kept, &water, &part), &mut tally);
    assert_eq!((counters.kept.get(), counters.to_game.get()), (2, 1));
    assert_eq!((tally.kept, tally.to_game), (0, 0));
    assert_eq!(seen().len(), 1);
}

#[test]
fn a_thread_s_tally_carries_over_from_call_to_call_until_it_flushes() {
    let counters = TriggerPairCounters::new();
    thread::scope(|scope| {
        scope.spawn(|| {
            let bodies = Bodies::new();
            let compound = ObjectWrapper::over(&bodies.creation);
            let part = ObjectWrapper::part_of(&bodies.creation, &compound);
            let water = ObjectWrapper::over(&bodies.water);
            let kept = TestAlgorithm::with_manifold(true, 1);
            let fresh = TestAlgorithm::new();
            let lever = lever(LeverMode::On, &counters, 3);
            for _ in 0..2 {
                // SAFETY: the test's live algorithm, manifold, wrappers and proxies.
                unsafe { lever.run_on_thread(pair(&kept, &water, &part)) };
            }
            assert_eq!(counters.kept.get(), 0);
            // SAFETY: as above.
            unsafe { lever.run_on_thread(pair(&fresh, &part, &water)) };
        });
    });
    assert_eq!((counters.kept.get(), counters.to_game.get()), (2, 1));
}
