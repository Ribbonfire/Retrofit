use std::cell::Cell;
use std::ptr;
use std::sync::atomic::AtomicBool;

use super::test_trees::{
    Forest, Nested, State, counting_game, game, game_leaf_calls, moved, random_transform,
};
use super::*;
use crate::hooks::optimization::test_choices::Choices;

thread_local! {
    static PANIC_NEXT: Cell<bool> = const { Cell::new(false) };
}

/// The hook `Lever::collect` calls before our walk: panics when the test asked for it.
pub(super) fn panic_if_asked() {
    if PANIC_NEXT.take() {
        panic!("a panic the test asked for");
    }
}

const IDENTITY: Transform = Transform {
    basis: [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ],
    origin: [0.0; 4],
};

fn collect(roots: [*const DbvtNode; 2], m: &Transform, t: f32) -> Result<Vec<LeafPair>, NullChild> {
    let (mut stack, mut pairs) = (Vec::new(), Vec::new());
    // SAFETY: live forests and transform.
    unsafe { traverse::collect(roots, m, t, &mut stack, &mut pairs) }.map(|()| pairs)
}

struct Bench {
    game: Game,
    counters: TreePairCounters,
    stopped: AtomicBool,
}

impl Bench {
    fn new(game: Game) -> Self {
        Self {
            game,
            counters: TreePairCounters::new(),
            stopped: AtomicBool::new(false),
        }
    }

    fn lever(&self, mode: LeverMode) -> Lever<'_> {
        Lever {
            game: &self.game,
            mode,
            counters: &self.counters,
            stopped: &self.stopped,
        }
    }
}

fn call(
    roots: [*const DbvtNode; 2],
    transform: &Transform,
    state: *mut State,
    threshold: f32,
) -> Call {
    Call {
        roots,
        transform,
        state: state.cast(),
        threshold,
    }
}

// A tree of `leaves` leaves, all on one box: with the identity transform every pair of two such trees passes.
fn stacked(forest: &mut Forest, leaves: usize) -> *const DbvtNode {
    let leaves = (0..leaves)
        .map(|_| forest.leaf([-1.0; 3], [1.0; 3]))
        .collect();
    forest.join(leaves)
}

#[test]
fn ours_collects_the_game_s_leaf_calls_on_random_trees() {
    let mut choices = Choices::new(0x5eed_0011);
    let (mut leaf_calls, mut with_calls) = (0, 0);
    for case in 0..400 {
        let mut forest = Forest::with_capacity(512);
        let loose = choices.chance(30);
        let roots = [0, 1].map(|_| {
            let leaves = 1 + choices.below(64);
            forest.random(&mut choices, leaves, [0.0; 3], loose)
        });
        let skewed = choices.chance(30);
        let m = random_transform(&mut choices, 3.0, skewed);
        let t = choices.float(-0.1, 0.3);
        let expected = game_leaf_calls(roots, &m, t);
        assert_eq!(collect(roots, &m, t), Ok(expected.clone()), "case {case}");
        leaf_calls += expected.len();
        with_calls += usize::from(!expected.is_empty());
    }
    assert!(
        leaf_calls > 5_000 && with_calls > 200,
        "{leaf_calls} leaf calls, {with_calls} cases with any"
    );
}

#[test]
fn nan_infinities_signed_zeros_denormals_and_inverted_boxes_test_as_the_game_s() {
    let mut choices = Choices::new(0x5eed_0022);
    let specials = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -0.0,
        0.0,
        1e-40,
        -1e-40,
        f32::MAX,
    ];
    let special = |choices: &mut Choices| choices.pick(&specials);
    let mut leaf_calls = 0;
    for case in 0..300 {
        let mut forest = Forest::with_capacity(256);
        let roots = [0, 1].map(|_| {
            let leaves = 1 + choices.below(24);
            forest.random(&mut choices, leaves, [0.0; 3], false)
        });
        for _ in 0..1 + choices.below(6) {
            let value = special(&mut choices);
            forest.scramble(&mut choices, value);
        }
        let skewed = choices.chance(50);
        let mut m = random_transform(&mut choices, 2.0, skewed);
        if choices.chance(10) {
            let (row, column) = (choices.below(3), choices.below(3));
            m.basis[row][column] = special(&mut choices);
        }
        let t = if choices.chance(10) {
            -0.0
        } else {
            choices.float(0.0, 0.2)
        };
        let expected = game_leaf_calls(roots, &m, t);
        assert_eq!(collect(roots, &m, t), Ok(expected.clone()), "case {case}");
        leaf_calls += expected.len();
    }
    assert!(leaf_calls > 1_000, "{leaf_calls} leaf calls");
}

#[test]
fn boxes_touching_the_moved_bounds_exactly_or_one_step_off_test_as_the_game_s() {
    let mut choices = Choices::new(0x5eed_0033);
    let (mut touching, mut leaf_calls) = (0, 0);
    for case in 0..200 {
        let mut forest = Forest::with_capacity(512);
        let leaves = 1 + choices.below(32);
        let root1 = forest.random(&mut choices, leaves, [0.0; 3], false);
        let skewed = choices.chance(30);
        let m = random_transform(&mut choices, 1.0, skewed);
        let t = choices.float(0.0, 0.1);
        let targets = forest.leaves_under(root1);
        let count = 1 + choices.below(32);
        let leaves = (0..count)
            .map(|_| {
                let target = choices.pick(&targets);
                // SAFETY: a leaf of this forest.
                let [min, max] = moved(unsafe { &*target }, &m, t);
                let mut low = min.map(|v| v - 1.0);
                let mut high = max.map(|v| v + 1.0);
                let k = choices.below(3);
                match choices.below(4) {
                    0 => high[k] = min[k],
                    1 => high[k] = min[k].next_down(),
                    2 => low[k] = max[k],
                    _ => low[k] = max[k].next_up(),
                }
                touching += 1;
                forest.leaf(low, high)
            })
            .collect();
        let root0 = forest.join(leaves);
        let expected = game_leaf_calls([root0, root1], &m, t);
        assert_eq!(
            collect([root0, root1], &m, t),
            Ok(expected.clone()),
            "case {case}"
        );
        leaf_calls += expected.len();
    }
    assert!(
        touching > 1_000 && leaf_calls > 1_000,
        "{touching} touching boxes, {leaf_calls} leaf calls"
    );
}

#[test]
fn two_deep_chains_grow_the_stack_past_the_game_s_first_128_and_keep_the_order() {
    let mut forest = Forest::with_capacity(1_300);
    let roots = [0, 1].map(|_| forest.chain(300));
    let expected = game_leaf_calls(roots, &IDENTITY, 0.0);
    assert_eq!(expected.len(), 301 * 301);
    assert_eq!(collect(roots, &IDENTITY, 0.0), Ok(expected));
}

#[test]
fn null_roots_have_no_pairs_and_a_null_first_child_is_refused() {
    let mut forest = Forest::with_capacity(8);
    let leaf = forest.leaf([-1.0; 3], [1.0; 3]);
    assert_eq!(collect([ptr::null(), leaf], &IDENTITY, 0.0), Ok(vec![]));
    assert_eq!(collect([leaf, ptr::null()], &IDENTITY, 0.0), Ok(vec![]));
    let broken = forest.node([-1.0; 3], [1.0; 3], [ptr::null(), leaf]);
    assert_eq!(collect([broken, leaf], &IDENTITY, 0.0), Err(NullChild));
    assert_eq!(collect([leaf, broken], &IDENTITY, 0.0), Err(NullChild));
}

#[test]
fn on_mode_hands_the_game_s_leaf_calls_to_its_leaf_callback_without_its_traversal() {
    let bench = Bench::new(game());
    let mut choices = Choices::new(0x5eed_0044);
    let mut forest = Forest::with_capacity(512);
    let roots = [0, 1].map(|_| forest.random(&mut choices, 48, [0.0; 3], false));
    let m = random_transform(&mut choices, 1.0, false);
    let expected = game_leaf_calls(roots, &m, 0.05);
    assert!(expected.len() > 10, "{}", expected.len());
    let mut state = State::default();
    // SAFETY: a live forest, transform and state.
    unsafe {
        bench
            .lever(LeverMode::On)
            .run(call(roots, &m, &raw mut state, 0.05))
    };
    assert_eq!(state.leaf_calls, expected);
    assert_eq!(state.game_calls, 0);
    assert_eq!(bench.counters.traversed.get(), 1);
    assert_eq!(bench.counters.leaf_calls.get(), expected.len() as u64);
}

#[test]
fn a_null_first_child_sends_the_call_to_the_game_whole() {
    let bench = Bench::new(counting_game());
    let mut forest = Forest::with_capacity(8);
    let leaf = forest.leaf([-1.0; 3], [1.0; 3]);
    let broken = forest.node([-1.0; 3], [1.0; 3], [ptr::null(), leaf]);
    for mode in [LeverMode::On, LeverMode::Check] {
        let mut state = State::default();
        // SAFETY: as above; the counting game reads nothing of the trees.
        unsafe {
            bench
                .lever(mode)
                .run(call([broken, leaf], &IDENTITY, &raw mut state, 0.0))
        };
        assert_eq!(state.game_calls, 1, "{mode:?}");
        assert!(state.leaf_calls.is_empty(), "{mode:?}");
    }
    assert_eq!(bench.counters.null_child.get(), 2);
    assert_eq!(bench.counters.traversed.get(), 0);
}

#[test]
fn a_call_after_one_given_up_on_a_null_first_child_starts_from_clean_scratch() {
    let bench = Bench::new(counting_game());
    let mut forest = Forest::with_capacity(64);
    let leaf = forest.leaf([-1.0; 3], [1.0; 3]);
    let broken = forest.node([-1.0; 3], [1.0; 3], [ptr::null(), leaf]);
    let good = stacked(&mut forest, 3);
    let roots = [stacked(&mut forest, 3), stacked(&mut forest, 2)];
    let expected = game_leaf_calls(roots, &IDENTITY, 0.0);
    // The walk pops the second child's pair first: [good, broken] gives up with good's pair still on the stack,
    // [broken, good] gives up after collecting good's pairs.
    for children in [[good, broken], [broken, good]] {
        let top = forest.node([-1.0; 3], [1.0; 3], children);
        let lever = bench.lever(LeverMode::On);
        let mut given_up = State::default();
        let mut state = State::default();
        // SAFETY: as above; the counting game reads nothing of the trees.
        unsafe {
            lever.run(call([top, leaf], &IDENTITY, &raw mut given_up, 0.0));
            lever.run(call(roots, &IDENTITY, &raw mut state, 0.0));
        }
        assert_eq!(given_up.game_calls, 1);
        assert!(given_up.leaf_calls.is_empty());
        assert_eq!(state.leaf_calls, expected);
        assert_eq!(state.game_calls, 0);
    }
    assert_eq!(
        [
            bench.counters.null_child.get(),
            bench.counters.traversed.get()
        ],
        [2, 2]
    );
}

#[test]
fn off_mode_leaves_the_call_to_the_game_s_traversal_and_counts_nothing() {
    let bench = Bench::new(game());
    let mut forest = Forest::with_capacity(64);
    let roots = [stacked(&mut forest, 3), stacked(&mut forest, 2)];
    let mut state = State::default();
    // SAFETY: as above.
    unsafe {
        bench
            .lever(LeverMode::Off)
            .run(call(roots, &IDENTITY, &raw mut state, 0.0))
    };
    assert_eq!(state.leaf_calls, game_leaf_calls(roots, &IDENTITY, 0.0));
    assert_eq!(state.game_calls, 1);
    let counters = &bench.counters;
    assert_eq!(
        [
            counters.traversed.get(),
            counters.after_stop.get(),
            counters.equal.get(),
            counters.differ.get()
        ],
        [0; 4]
    );
}

#[test]
fn a_panic_in_ours_sends_the_call_to_the_game_and_stops_ours_for_good() {
    for mode in [LeverMode::On, LeverMode::Check] {
        let bench = Bench::new(game());
        let mut forest = Forest::with_capacity(64);
        let roots = [stacked(&mut forest, 4), stacked(&mut forest, 3)];
        let expected = game_leaf_calls(roots, &IDENTITY, 0.0);
        for (attempt, panic) in [true, false].into_iter().enumerate() {
            PANIC_NEXT.set(panic);
            let mut state = State::default();
            // SAFETY: as above.
            unsafe {
                bench
                    .lever(mode)
                    .run(call(roots, &IDENTITY, &raw mut state, 0.0))
            };
            assert_eq!(state.leaf_calls, expected, "{mode:?} attempt {attempt}");
            assert_eq!(state.game_calls, 1, "{mode:?} attempt {attempt}");
        }
        let counters = &bench.counters;
        assert_eq!(
            [
                counters.panicked.get(),
                counters.after_stop.get(),
                counters.traversed.get()
            ],
            [1, 1, 0],
            "{mode:?}"
        );
        assert_eq!(
            [counters.equal.get(), counters.differ.get()],
            [0, 0],
            "{mode:?}"
        );
    }
}

#[test]
fn check_mode_leaves_the_calls_to_the_game_and_finds_ours_equal_on_random_trees() {
    let bench = Bench::new(game());
    let mut choices = Choices::new(0x5eed_0055);
    let calls = 100;
    let mut leaf_calls = 0;
    for case in 0..calls {
        let mut forest = Forest::with_capacity(256);
        let roots = [0, 1].map(|_| {
            let leaves = 1 + choices.below(32);
            forest.random(&mut choices, leaves, [0.0; 3], false)
        });
        let skewed = choices.chance(30);
        let m = random_transform(&mut choices, 2.0, skewed);
        let expected = game_leaf_calls(roots, &m, 0.02);
        let mut state = State::default();
        // SAFETY: as above.
        unsafe {
            bench
                .lever(LeverMode::Check)
                .run(call(roots, &m, &raw mut state, 0.02))
        };
        assert_eq!(
            state.leaf_calls, expected,
            "case {case}: the game's calls, each once"
        );
        assert_eq!(state.game_calls, 1, "case {case}");
        leaf_calls += expected.len();
    }
    let counters = &bench.counters;
    assert_eq!(
        [
            counters.equal.get(),
            counters.differ.get(),
            counters.traversed.get()
        ],
        [calls, 0, calls]
    );
    assert_eq!(counters.leaf_calls.get(), leaf_calls as u64);
    assert!(leaf_calls > 200, "{leaf_calls} leaf calls");
}

#[test]
fn check_mode_counts_a_traversal_that_leaves_out_one_leaf_call() {
    let bench = Bench::new(game());
    let mut forest = Forest::with_capacity(64);
    let roots = [stacked(&mut forest, 3), stacked(&mut forest, 3)];
    let mut state = State {
        skip_leaf: Some(4),
        ..State::default()
    };
    // SAFETY: as above.
    unsafe {
        bench
            .lever(LeverMode::Check)
            .run(call(roots, &IDENTITY, &raw mut state, 0.0))
    };
    assert_eq!(state.leaf_calls.len(), 8);
    assert_eq!(
        [bench.counters.equal.get(), bench.counters.differ.get()],
        [0, 1]
    );
}

#[test]
fn check_mode_counts_a_traversal_that_makes_the_same_leaf_calls_in_another_order() {
    let bench = Bench::new(game());
    let mut forest = Forest::with_capacity(64);
    let roots = [stacked(&mut forest, 3), stacked(&mut forest, 3)];
    let mut state = State {
        last_leaf: Some(0),
        ..State::default()
    };
    // SAFETY: as above.
    unsafe {
        bench
            .lever(LeverMode::Check)
            .run(call(roots, &IDENTITY, &raw mut state, 0.0))
    };
    let mut expected = game_leaf_calls(roots, &IDENTITY, 0.0);
    assert_ne!(state.leaf_calls, expected);
    state.leaf_calls.sort_unstable();
    expected.sort_unstable();
    assert_eq!(state.leaf_calls, expected);
    assert_eq!(
        [bench.counters.equal.get(), bench.counters.differ.get()],
        [0, 1]
    );
}

// The leaf calls of an outer call whose first leaf call makes a nested one: the outer's first, then the nested
// call's, then the rest of the outer's.
fn nested_order(outer: &[LeafPair], inner: &[LeafPair]) -> Vec<LeafPair> {
    [&outer[..1], inner, &outer[1..]].concat()
}

// Runs an outer call on `outer_roots` whose first leaf call makes a call on `inner_roots`, both on one state, and
// returns the leaf calls and the game's traversal calls.
fn run_nested(
    lever: &Lever<'_>,
    outer_roots: [*const DbvtNode; 2],
    inner_roots: [*const DbvtNode; 2],
    stop_first: bool,
) -> (Vec<LeafPair>, usize) {
    let mut state = State::default();
    let state_at = &raw mut state;
    let nested = Nested {
        lever: ptr::from_ref(lever).cast(),
        call: call(inner_roots, &IDENTITY, state_at, 0.0),
        stop_first,
    };
    // SAFETY: the state is live and written only through the pointer the calls use; the forests, the transform and
    // the lever outlive both calls.
    unsafe {
        (*state_at).nested = Some(nested);
        lever.run(call(outer_roots, &IDENTITY, state_at, 0.0));
    }
    (state.leaf_calls, state.game_calls)
}

#[test]
fn a_call_nested_in_a_leaf_callback_works_apart_in_both_modes() {
    let mut forest = Forest::with_capacity(64);
    let outer_roots = [stacked(&mut forest, 3), stacked(&mut forest, 2)];
    let inner_roots = [stacked(&mut forest, 2), stacked(&mut forest, 4)];
    let outer = game_leaf_calls(outer_roots, &IDENTITY, 0.0);
    let inner = game_leaf_calls(inner_roots, &IDENTITY, 0.0);
    for mode in [LeverMode::On, LeverMode::Check] {
        let bench = Bench::new(game());
        let (leaf_calls, game_calls) =
            run_nested(&bench.lever(mode), outer_roots, inner_roots, false);
        assert_eq!(leaf_calls, nested_order(&outer, &inner), "{mode:?}");
        let counters = &bench.counters;
        assert_eq!(counters.traversed.get(), 2, "{mode:?}");
        if mode == LeverMode::Check {
            assert_eq!([counters.equal.get(), counters.differ.get()], [2, 0]);
            assert_eq!(game_calls, 2);
        } else {
            assert_eq!(game_calls, 0);
        }
    }
}

#[test]
fn a_call_nested_after_ours_stopped_stays_out_of_the_outer_call_s_record() {
    let mut forest = Forest::with_capacity(64);
    let outer_roots = [stacked(&mut forest, 2), stacked(&mut forest, 2)];
    let inner_roots = [stacked(&mut forest, 3), stacked(&mut forest, 1)];
    let bench = Bench::new(game());
    let (leaf_calls, game_calls) = run_nested(
        &bench.lever(LeverMode::Check),
        outer_roots,
        inner_roots,
        true,
    );
    let outer = game_leaf_calls(outer_roots, &IDENTITY, 0.0);
    let inner = game_leaf_calls(inner_roots, &IDENTITY, 0.0);
    assert_eq!(leaf_calls, nested_order(&outer, &inner));
    assert_eq!(game_calls, 2);
    let counters = &bench.counters;
    assert_eq!(
        [
            counters.equal.get(),
            counters.differ.get(),
            counters.after_stop.get()
        ],
        [1, 0, 1]
    );
}
