use std::cell::Cell;
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::AtomicBool;

use super::*;
use crate::game::bullet::islands::test_objects::{
    ACTIVE_TAG, ALLOCATOR, BodySpec, DISABLE_DEACTIVATION, STATIC_OBJECT, WANTS_DEACTIVATION,
    World, model_add_manifolds, take_activated, test_activate, test_get_island,
    test_manifold_by_index, test_manifold_pointer, test_needs_response, test_num_manifolds,
};
use crate::game::bullet::islands::{ISLAND_SLEEPING, KINEMATIC_OBJECT, NO_CONTACT_RESPONSE};
use crate::hooks::optimization::test_choices::Choices;

thread_local! {
    static GAME_CALLS: Cell<usize> = const { Cell::new(0) };
}

// The game's function, for tests that must not reach it or must reach it without its work done: it only counts calls.
unsafe extern "C" fn counted_game(_manager: *mut IslandManager, _dispatcher: *mut Dispatcher) {
    GAME_CALLS.set(GAME_CALLS.get() + 1);
}

unsafe extern "C" fn failing_alloc(_size: usize, _alignment: i32) -> *mut c_void {
    ptr::null_mut()
}

fn game(add_manifolds: AddManifoldsFn) -> Game {
    Game {
        add_manifolds,
        get_island: test_get_island,
        activate: test_activate,
        allocator: ALLOCATOR,
        needs_response: test_needs_response,
        num_manifolds: test_num_manifolds,
        manifold_by_index: test_manifold_by_index,
        manifold_pointer: test_manifold_pointer,
    }
}

// The game's loop with every wake it made undone: it files what the loop files and leaves the bodies as they were.
unsafe extern "C" fn model_that_wakes_no_one(
    manager: *mut IslandManager,
    dispatcher: *mut Dispatcher,
) {
    // SAFETY: a test world's manager and dispatcher, with no null body or manifold.
    unsafe {
        let array = test_manifold_pointer(dispatcher);
        let mut before = Vec::new();
        for k in 0..test_num_manifolds(dispatcher).max(0) as usize {
            let (body0, body1) = islands::bodies(*array.add(k));
            before.extend([body0, body1].map(|body| (body, islands::activation(body))));
        }
        model_add_manifolds(manager, dispatcher);
        // In reverse, so a body listed twice ends with its first, untouched reading.
        for (body, activation) in before.into_iter().rev() {
            islands::set_activation(body, activation);
        }
    }
}

struct Bench {
    game: Game,
    mode: LeverMode,
    counters: ManifoldCounters,
    stopped: AtomicBool,
}

impl Bench {
    fn new(game: Game, mode: LeverMode) -> Self {
        Self {
            game,
            mode,
            counters: ManifoldCounters::new(),
            stopped: AtomicBool::new(false),
        }
    }

    fn run(&self, world: &mut World) {
        let lever = Lever {
            game: &self.game,
            mode: self.mode,
            counters: &self.counters,
            stopped: &self.stopped,
        };
        // SAFETY: the world's own manager and dispatcher.
        unsafe { lever.run(world.manager(), world.dispatcher()) };
    }
}

// What a filing left in a world: the islands' contents and capacities, the bodies' activation fields, and the bodies
// activate was called on, in order.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    contents: Vec<Vec<usize>>,
    capacities: Vec<i32>,
    activations: Vec<(i32, u32)>,
    activated: Vec<usize>,
}

fn outcome(world: &World) -> Outcome {
    Outcome {
        contents: world.island_contents(),
        capacities: world.island_capacities(),
        activations: world.activations(),
        activated: world.body_indices(&take_activated()),
    }
}

// The game's loop alone on a world made from `spec`.
fn by_the_model(spec: &WorldSpec) -> Outcome {
    let mut world = spec.world();
    take_activated();
    // SAFETY: the world's own manager and dispatcher, no null body or manifold.
    unsafe { model_add_manifolds(world.manager(), world.dispatcher()) };
    outcome(&world)
}

struct WorldSpec {
    bodies: Vec<BodySpec>,
    pairs: Vec<(Option<usize>, Option<usize>)>,
    islands: Vec<i32>,
}

impl WorldSpec {
    // Up to 30 bodies of every flag and state the loop distinguishes, up to 90 manifolds between them (including a
    // body with itself), and some of the tags' islands active.
    fn random(choices: &mut Choices) -> Self {
        const FLAGS: [i32; 6] = [
            0,
            0,
            KINEMATIC_OBJECT,
            STATIC_OBJECT,
            NO_CONTACT_RESPONSE,
            KINEMATIC_OBJECT | NO_CONTACT_RESPONSE,
        ];
        const STATES: [i32; 5] = [
            ACTIVE_TAG,
            ISLAND_SLEEPING,
            ISLAND_SLEEPING,
            WANTS_DEACTIVATION,
            DISABLE_DEACTIVATION,
        ];
        let body_count = 1 + choices.below(30);
        let bodies = (0..body_count)
            .map(|_| BodySpec {
                flags: choices.pick(&FLAGS),
                tag: choices.below(8) as i32 - 1,
                state: choices.pick(&STATES),
            })
            .collect();
        let pairs = (0..choices.below(91))
            .map(|_| {
                (
                    Some(choices.below(body_count)),
                    Some(choices.below(body_count)),
                )
            })
            .collect();
        let islands = (0..7).filter(|_| choices.below(4) != 0).collect();
        Self {
            bodies,
            pairs,
            islands,
        }
    }

    fn world(&self) -> World {
        World::new(&self.bodies, &self.pairs, &self.islands)
    }
}

#[test]
fn ours_files_every_random_world_exactly_as_the_game_s_loop() {
    let bench = Bench::new(game(counted_game), LeverMode::On);
    let mut choices = Choices::new(0x9e37_79b9_7f4a_7c15);
    let (mut appended, mut woken) = (0, 0);
    for trial in 0..2000 {
        let spec = WorldSpec::random(&mut choices);
        let want = by_the_model(&spec);
        let mut world = spec.world();
        bench.run(&mut world);
        let got = outcome(&world);
        assert_eq!(got, want, "trial {trial}");
        appended += want.contents.iter().map(Vec::len).sum::<usize>();
        woken += want.activated.len();
    }
    assert_eq!(bench.counters.filed.get(), 2000);
    assert_eq!(GAME_CALLS.get(), 0);
    // The random worlds reach every branch many times over.
    assert!(
        appended > 10_000 && woken > 1_000,
        "{appended} appended, {woken} woken"
    );
}

#[test]
fn a_wake_inside_the_call_changes_the_decisions_after_it() {
    // Manifold 0 joins two sleeping bodies and is skipped; manifold 1's kinematic body wakes body 1; manifold 2 joins
    // body 1 with sleeping body 0 again, and is now filed.
    let asleep = |tag| BodySpec {
        flags: 0,
        tag,
        state: ISLAND_SLEEPING,
    };
    let kinematic = BodySpec {
        flags: KINEMATIC_OBJECT,
        tag: -1,
        state: ACTIVE_TAG,
    };
    let spec = WorldSpec {
        bodies: vec![asleep(3), asleep(3), kinematic],
        pairs: vec![(Some(0), Some(1)), (Some(2), Some(1)), (Some(1), Some(0))],
        islands: vec![3],
    };
    let bench = Bench::new(game(counted_game), LeverMode::On);
    let mut world = spec.world();
    take_activated();
    bench.run(&mut world);
    let got = outcome(&world);
    assert_eq!(got.contents, [vec![1, 2]]);
    assert_eq!(got.activated, [1]);
    assert_eq!(got, by_the_model(&spec));
}

fn awake(tag: i32) -> BodySpec {
    BodySpec {
        flags: 0,
        tag,
        state: ACTIVE_TAG,
    }
}

fn two_bodies_one_island() -> WorldSpec {
    WorldSpec {
        bodies: vec![awake(0), awake(0)],
        pairs: vec![(Some(0), Some(1)), (Some(1), Some(0))],
        islands: vec![0],
    }
}

#[test]
fn a_null_body_or_manifold_leaves_the_call_to_the_game_untouched() {
    let with_null_body = WorldSpec {
        pairs: vec![(Some(0), Some(1)), (Some(1), None)],
        ..two_bodies_one_island()
    };
    let bench = Bench::new(game(counted_game), LeverMode::On);
    let mut world = with_null_body.world();
    take_activated();
    bench.run(&mut world);
    let mut world_with_null_manifold = two_bodies_one_island().world();
    world_with_null_manifold.null_manifold(1);
    bench.run(&mut world_with_null_manifold);
    assert_eq!(world.island_contents(), [Vec::<usize>::new()]);
    assert_eq!(
        world_with_null_manifold.island_contents(),
        [Vec::<usize>::new()]
    );
    assert!(take_activated().is_empty());
    assert_eq!(bench.counters.null_body.get(), 2);
    assert_eq!(bench.counters.filed.get(), 0);
    assert_eq!(GAME_CALLS.get(), 2);
}

#[test]
fn a_dispatcher_whose_slots_are_not_the_verified_ones_goes_to_the_game() {
    let other: NeedsResponseFn = test_needs_response;
    for slot in [
        NEEDS_RESPONSE_SLOT,
        NUM_MANIFOLDS_SLOT,
        MANIFOLD_BY_INDEX_SLOT,
        MANIFOLD_POINTER_SLOT,
    ] {
        let bench = Bench::new(game(counted_game), LeverMode::On);
        let mut world = two_bodies_one_island().world();
        world.set_dispatcher_slot(slot, other as usize + 1);
        bench.run(&mut world);
        assert_eq!(
            world.island_contents(),
            [Vec::<usize>::new()],
            "slot {slot}"
        );
        assert_eq!(bench.counters.foreign_dispatcher.get(), 1);
    }
    assert_eq!(GAME_CALLS.get(), 4);
}

#[test]
fn a_lever_called_off_is_the_game_s_function() {
    let bench = Bench::new(game(counted_game), LeverMode::Off);
    let mut world = two_bodies_one_island().world();
    bench.run(&mut world);
    assert_eq!(world.island_contents(), [Vec::<usize>::new()]);
    assert_eq!(
        bench.counters.snapshot(),
        ManifoldCounters::new().snapshot()
    );
    assert_eq!(GAME_CALLS.get(), 1);
}

#[test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "the panic is a checked overflow, which only a test build checks"
)]
fn a_panic_once_ours_has_started_filing_stops_ours_and_the_game_does_not_file_on_top() {
    let bench = Bench::new(game(counted_game), LeverMode::On);
    let mut world = two_bodies_one_island().world();
    world.overfull_island(0);
    bench.run(&mut world);
    assert_eq!(bench.counters.panicked.get(), 1);
    assert_eq!(bench.counters.filed.get(), 0);
    assert!(bench.stopped.load(Ordering::Relaxed));
    assert_eq!(GAME_CALLS.get(), 0);
}

#[test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "the panic is a checked overflow, which only a test build checks"
)]
fn a_panic_in_check_mode_leaves_the_game_s_one_filing_and_stops_ours() {
    let bench = Bench::new(game(counted_game), LeverMode::Check);
    let mut world = two_bodies_one_island().world();
    world.overfull_island(0);
    bench.run(&mut world);
    assert_eq!(bench.counters.panicked.get(), 1);
    assert_eq!(bench.counters.equal.get() + bench.counters.differ.get(), 0);
    assert!(bench.stopped.load(Ordering::Relaxed));
    assert_eq!(GAME_CALLS.get(), 1, "the game filed the call once");
}

#[test]
fn once_stopped_every_call_goes_to_the_game() {
    let bench = Bench::new(game(counted_game), LeverMode::On);
    bench.stopped.store(true, Ordering::Relaxed);
    let mut world = two_bodies_one_island().world();
    bench.run(&mut world);
    assert_eq!(world.island_contents(), [Vec::<usize>::new()]);
    assert_eq!(bench.counters.after_stop.get(), 1);
    assert_eq!(GAME_CALLS.get(), 1);
}

#[test]
fn a_call_with_no_manifolds_is_filed_with_nothing_to_do() {
    let bench = Bench::new(game(counted_game), LeverMode::On);
    let mut world = World::new(&[awake(0)], &[], &[0]);
    bench.run(&mut world);
    assert_eq!(bench.counters.filed.get(), 1);
    assert_eq!(GAME_CALLS.get(), 0);
}

#[test]
fn a_failed_allocation_loses_only_its_manifolds_wakes_as_the_game_and_stops_ours() {
    let kinematic = BodySpec {
        flags: KINEMATIC_OBJECT,
        tag: 0,
        state: ACTIVE_TAG,
    };
    let asleep = BodySpec {
        flags: 0,
        tag: 0,
        state: ISLAND_SLEEPING,
    };
    let spec = WorldSpec {
        bodies: vec![kinematic, asleep, awake(0)],
        pairs: vec![(Some(0), Some(1)), (Some(2), Some(1))],
        islands: vec![0],
    };
    let want = by_the_model(&spec);
    let failing = Game {
        allocator: Allocator {
            alloc: failing_alloc,
            free: ALLOCATOR.free,
        },
        ..game(counted_game)
    };
    let bench = Bench::new(failing, LeverMode::On);
    let mut world = spec.world();
    bench.run(&mut world);
    let got = outcome(&world);
    assert_eq!(want.contents, [vec![0, 1]]);
    assert_eq!(got.contents, [Vec::<usize>::new()]);
    assert_eq!(
        (got.activations, got.activated),
        (want.activations, want.activated)
    );
    assert_eq!(bench.counters.filed.get(), 1);
    assert_eq!(bench.counters.alloc_failed.get(), 2);
    assert!(bench.stopped.load(Ordering::Relaxed));
}

#[test]
fn check_mode_leaves_the_game_s_filing_and_finds_ours_equal_on_random_worlds() {
    let bench = Bench::new(game(model_add_manifolds), LeverMode::Check);
    let mut choices = Choices::new(0x2545_f491_4f6c_dd1d);
    for trial in 0..300 {
        let spec = WorldSpec::random(&mut choices);
        let want = by_the_model(&spec);
        let mut world = spec.world();
        bench.run(&mut world);
        // The detour woke bodies first and the game woke them again, so only the final fields are the game's alone.
        let got = outcome(&world);
        assert_eq!(
            (got.contents, got.activations),
            (want.contents, want.activations),
            "trial {trial}"
        );
    }
    assert_eq!(bench.counters.filed.get(), 300);
    assert_eq!(bench.counters.equal.get(), 300);
    assert_eq!(bench.counters.differ.get(), 0);
}

#[test]
fn check_mode_undoes_ours_and_counts_where_the_game_filed_otherwise() {
    // A "game" that files nothing and wakes nothing: the detour's appends and wakes must be undone, and the call
    // differs.
    let kinematic = BodySpec {
        flags: KINEMATIC_OBJECT,
        tag: 0,
        state: ACTIVE_TAG,
    };
    let asleep = BodySpec {
        flags: 0,
        tag: 0,
        state: ISLAND_SLEEPING,
    };
    let spec = WorldSpec {
        bodies: vec![kinematic, asleep],
        pairs: vec![(Some(0), Some(1))],
        islands: vec![0],
    };
    let bench = Bench::new(game(counted_game), LeverMode::Check);
    let mut world = spec.world();
    let before = world.activations();
    take_activated();
    bench.run(&mut world);
    assert_eq!(world.island_contents(), [Vec::<usize>::new()]);
    assert_eq!(world.activations(), before);
    assert_eq!(
        world.body_indices(&take_activated()),
        [1],
        "ours woke body 1 before it was undone"
    );
    assert_eq!(bench.counters.differ.get(), 1);
    assert_eq!(GAME_CALLS.get(), 1);
}

#[test]
fn check_mode_counts_a_call_whose_filing_differs_only_in_a_wake() {
    // The detour wakes body 1 as the game's loop does; this "game" files the same manifold and wakes nothing.
    let kinematic = BodySpec {
        flags: KINEMATIC_OBJECT,
        tag: 0,
        state: ACTIVE_TAG,
    };
    let asleep = BodySpec {
        flags: 0,
        tag: 0,
        state: ISLAND_SLEEPING,
    };
    let spec = WorldSpec {
        bodies: vec![kinematic, asleep],
        pairs: vec![(Some(0), Some(1))],
        islands: vec![0],
    };
    let bench = Bench::new(game(model_that_wakes_no_one), LeverMode::Check);
    let mut world = spec.world();
    bench.run(&mut world);
    assert_eq!(
        world.island_contents(),
        [vec![0]],
        "the game's filing stands"
    );
    assert_eq!(
        (bench.counters.equal.get(), bench.counters.differ.get()),
        (0, 1)
    );
}

#[test]
fn check_mode_with_a_failed_allocation_keeps_the_game_s_filing_and_stops_ours() {
    let failing = Game {
        allocator: Allocator {
            alloc: failing_alloc,
            free: ALLOCATOR.free,
        },
        ..game(model_add_manifolds)
    };
    let bench = Bench::new(failing, LeverMode::Check);
    let spec = two_bodies_one_island();
    let want = by_the_model(&spec);
    let mut world = spec.world();
    bench.run(&mut world);
    assert_eq!(world.island_contents(), want.contents);
    assert_eq!(bench.counters.alloc_failed.get(), 2);
    assert_eq!(bench.counters.differ.get(), 1);
    assert!(bench.stopped.load(Ordering::Relaxed));
}

#[test]
fn check_mode_hands_a_call_with_a_null_body_to_the_game() {
    let spec = WorldSpec {
        pairs: vec![(None, Some(0))],
        ..two_bodies_one_island()
    };
    let bench = Bench::new(game(counted_game), LeverMode::Check);
    let mut world = spec.world();
    bench.run(&mut world);
    assert_eq!(bench.counters.null_body.get(), 1);
    assert_eq!(bench.counters.equal.get() + bench.counters.differ.get(), 0);
    assert_eq!(GAME_CALLS.get(), 1);
}
