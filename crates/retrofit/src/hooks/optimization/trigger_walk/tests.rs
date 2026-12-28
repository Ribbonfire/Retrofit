use std::cell::{Cell, RefCell};
use std::ptr;

use super::*;
use crate::game::bullet::compound::{ManifoldResult, PairCache};
use crate::game::bullet::contact::ObjectWrapper;
use crate::game::bullet::contact::test_proxies::{CHARACTER_VTABLE, TestProxy, WATER_VTABLE};
use crate::game::bullet::convex::test_algorithms::{TestAlgorithm, manifold_of};
use crate::game::bullet::islands::test_objects::body_with_flags;
use crate::game::bullet::islands::{CollisionObject, NO_CONTACT_RESPONSE};
use crate::game::bullet::test_objects::array_to_read;
use crate::hooks::optimization::test_choices::Choices;

const CONVEX_VTABLE: usize = 0x7112_b600;
const OTHER_VTABLE: usize = 0x7112_b6e0;

const GAME: Game = Game {
    walk: model_walk,
    leaf: fake_leaf,
    convex_vtable: CONVEX_VTABLE,
    water_vtable: WATER_VTABLE,
};

/// What a leaf call does besides being recorded.
#[derive(Clone, Copy, Default)]
enum LeafDoes {
    #[default]
    Nothing,
    /// Empties this algorithm's manifold.
    Drops(*mut ConvexAlgorithm),
    /// Runs another scene's walk in check mode.
    Walks(*const Scene),
}

thread_local! {
    static SEEN: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
    static WALKS: Cell<usize> = const { Cell::new(0) };
    static LEAF_DOES: Cell<LeafDoes> = const { Cell::new(LeafDoes::Nothing) };
    /// Makes the model visit a node's first child first, unlike the game.
    static FIRST_CHILD_FIRST: Cell<bool> = const { Cell::new(false) };
}

// The game's walk, from its disassembly: pop a node, drop it if its box does not overlap, then push its two children or
// call the leaf function. The model notes each leaf call, as the recorder does in check mode.
unsafe extern "C-unwind" fn model_walk(
    _tree: *const c_void,
    root: *const DbvtNode,
    bounds: *const Bounds,
    _stack: *mut c_void,
    callback: *const LeafCallback,
) {
    WALKS.set(WALKS.get() + 1);
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        // SAFETY: the test's live nodes and bounds.
        let (node, bounds) = unsafe { (&*node, &*bounds) };
        let apart = (0..3)
            .any(|axis| bounds.max[axis] < node.min[axis] || node.max[axis] < bounds.min[axis]);
        if apart {
            continue;
        }
        let [first, second] = node.children;
        if second.is_null() {
            let child = first as usize as i32;
            check::note(child);
            // SAFETY: the test's own leaf function, whose shape argument is only compared.
            unsafe { fake_leaf(callback, shape_of(child as usize), child) };
        } else if FIRST_CHILD_FIRST.get() {
            stack.extend([second, first]);
        } else {
            stack.extend([first, second]);
        }
    }
}

unsafe extern "C-unwind" fn fake_leaf(_: *const LeafCallback, shape: *const c_void, child: i32) {
    assert_eq!(shape, shape_of(child as usize));
    SEEN.with_borrow_mut(|seen| seen.push(child));
    match LEAF_DOES.take() {
        LeafDoes::Nothing => {}
        // SAFETY: the scene's live algorithm.
        LeafDoes::Drops(algorithm) => unsafe { (*manifold_of(algorithm)).set_point_count(0) },
        LeafDoes::Walks(scene) => {
            let counters = TriggerWalkCounters::new();
            // SAFETY: a scene that outlives the call.
            unsafe { (*scene).run(LeverMode::Check, &counters) };
            assert_eq!(counters.equal.get(), 1);
        }
    }
}

fn shape_of(child: usize) -> *const c_void {
    (0x5000 + child * 16) as *const c_void
}

/// A child's pair with the water.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pairing {
    Kept,
    NoPoint,
    OtherClass,
    NoAlgorithm,
    None,
}

/// A creation against the water in test memory, with everything one walk reads.
struct Scene {
    nodes: Vec<*mut DbvtNode>,
    root: *const DbvtNode,
    children: Vec<Child>,
    pairs: Vec<ChildPair>,
    algorithms: Vec<TestAlgorithm>,
    bounds: Bounds,
    threshold: f32,
    creation_flags: i32,
    other_flags: i32,
    other_vtable: usize,
}

impl Drop for Scene {
    fn drop(&mut self) {
        for &node in &self.nodes {
            // SAFETY: each came from Box::into_raw in `node`.
            drop(unsafe { Box::from_raw(node) });
        }
    }
}

type Corners = [[f32; 4]; 2];
/// The name of a case, and its change to a scene the lever would otherwise handle.
type Case = (&'static str, fn(&mut Scene));

impl Scene {
    /// A creation whose children have these boxes and pairs, in a tree built by `join`, against water from -1 to 1.
    fn new(
        parts: &[(Corners, Pairing)],
        join: impl FnMut(&[*mut DbvtNode]) -> (usize, usize),
    ) -> Self {
        let mut scene = Self {
            nodes: Vec::new(),
            root: ptr::null(),
            children: Vec::new(),
            pairs: Vec::new(),
            algorithms: Vec::new(),
            bounds: Bounds {
                min: [-1.0; 4],
                max: [1.0; 4],
            },
            threshold: 0.0,
            creation_flags: 0,
            other_flags: NO_CONTACT_RESPONSE,
            other_vtable: WATER_VTABLE,
        };
        for (index, &(corners, pairing)) in parts.iter().enumerate() {
            let leaf = scene.node(corners, [index as *const DbvtNode, ptr::null()]);
            // SAFETY: a child is bytes, pointers and integers.
            let mut child: Child = unsafe { mem::zeroed() };
            (child.shape, child.leaf) = (shape_of(index), leaf);
            scene.children.push(child);
            scene.pair(index as i32, pairing);
        }
        scene.link(join);
        scene
    }

    fn node(&mut self, [min, max]: Corners, children: [*const DbvtNode; 2]) -> *mut DbvtNode {
        let node = Box::into_raw(Box::new(DbvtNode::new(min, max, children)));
        self.nodes.push(node);
        node
    }

    fn pair(&mut self, child: i32, pairing: Pairing) {
        let algorithm = match pairing {
            Pairing::Kept => TestAlgorithm::with_manifold(true, 1).of_class(CONVEX_VTABLE),
            Pairing::NoPoint => TestAlgorithm::with_manifold(true, 0).of_class(CONVEX_VTABLE),
            Pairing::OtherClass => TestAlgorithm::with_manifold(true, 1).of_class(OTHER_VTABLE),
            Pairing::NoAlgorithm => TestAlgorithm::new(),
            Pairing::None => return,
        };
        // SAFETY: a pair is integers and a pointer.
        let mut pair: ChildPair = unsafe { mem::zeroed() };
        pair.child = child;
        if pairing != Pairing::NoAlgorithm {
            pair.algorithm = algorithm.pointer();
        }
        self.pairs.push(pair);
        self.algorithms.push(algorithm);
    }

    // Joins two open nodes, picked by `join`, under a new one until only the root is left.
    fn link(&mut self, mut join: impl FnMut(&[*mut DbvtNode]) -> (usize, usize)) {
        let mut open = self.nodes.clone();
        while open.len() > 1 {
            let (first, second) = join(&open);
            let (a, b) = (open[first], open[second]);
            // SAFETY: the scene's live nodes.
            let corners = unsafe {
                [
                    std::array::from_fn(|lane| (*a).min[lane].min((*b).min[lane])),
                    std::array::from_fn(|lane| (*a).max[lane].max((*b).max[lane])),
                ]
            };
            let parent = self.node(corners, [a, b]);
            // SAFETY: as above.
            unsafe {
                (*a).parent = parent;
                (*b).parent = parent;
            }
            open.retain(|&node| node != a && node != b);
            open.push(parent);
        }
        self.root = open[0];
    }

    fn call<T>(&self, call: impl FnOnce(&Walk) -> T) -> T {
        let proxy = TestProxy::with_vtable(self.other_vtable);
        let creation: CollisionObject = body_with_flags(self.creation_flags);
        let mut other = body_with_flags(self.other_flags);
        other.set_user_pointer(proxy.pointer());
        // SAFETY: each is bytes, integers and pointers; the arrays are set below.
        let (mut shape, mut cache, mut result): (CompoundShape, PairCache, ManifoldResult) =
            unsafe { (mem::zeroed(), mem::zeroed(), mem::zeroed()) };
        shape.children = array_to_read(&self.children);
        cache.pairs = array_to_read(&self.pairs);
        result.threshold = self.threshold;
        let compound = ObjectWrapper::over(&creation).with_shape(ptr::from_ref(&shape).cast());
        let water = ObjectWrapper::over(&other);
        let callback = LeafCallback {
            compound: &compound,
            other: &water,
            dispatcher: ptr::null(),
            info: ptr::null(),
            result: &result,
            pairs: &cache,
        };
        call(&Walk {
            tree: ptr::null(),
            root: self.root,
            bounds: &self.bounds,
            stack: ptr::null_mut(),
            callback: &callback,
        })
    }

    /// Runs one walk through the lever. Returns the children the leaf function saw and how often the game's walk ran.
    fn run(&self, mode: LeverMode, counters: &TriggerWalkCounters) -> (Vec<i32>, usize) {
        let (outer_seen, outer_walks) = (SEEN.take(), WALKS.replace(0));
        // SAFETY: the scene's live objects.
        self.call(|walk| unsafe { run(walk, &GAME, mode, counters) });
        (SEEN.replace(outer_seen), WALKS.replace(outer_walks))
    }

    fn plan(&self) -> Plan {
        // SAFETY: the scene's live objects.
        self.call(|walk| unsafe { plan(walk, &GAME, &mut Scratch::default()) })
    }

    fn by_game(&self) -> Vec<i32> {
        self.run(LeverMode::Off, &TriggerWalkCounters::new()).0
    }
}

fn boxed(center: f32) -> Corners {
    [[center - 0.25; 4], [center + 0.25; 4]]
}

const IN: f32 = 0.0;
const OUT: f32 = 5.0;

fn last_two(open: &[*mut DbvtNode]) -> (usize, usize) {
    (open.len() - 2, open.len() - 1)
}

/// `kept` parts in the water that keep a point, then the others at their given centres.
fn scene(kept: usize, others: &[(f32, Pairing)]) -> Scene {
    let parts: Vec<_> = (0..kept)
        .map(|_| (boxed(IN), Pairing::Kept))
        .chain(others.iter().map(|&(at, pairing)| (boxed(at), pairing)))
        .collect();
    Scene::new(&parts, last_two)
}

fn random_scene(choices: &mut Choices) -> Scene {
    let parts: Vec<_> = (0..1 + choices.below(60))
        .map(|_| {
            let corner: [f32; 4] = std::array::from_fn(|_| choices.float(-2.5, 1.5));
            let size: [f32; 4] = std::array::from_fn(|_| choices.float(0.0, 1.0));
            let corners = [
                corner,
                std::array::from_fn(|lane| corner[lane] + size[lane]),
            ];
            let pairing = if choices.chance(75) {
                Pairing::Kept
            } else {
                choices.pick(&[
                    Pairing::NoPoint,
                    Pairing::OtherClass,
                    Pairing::NoAlgorithm,
                    Pairing::None,
                ])
            };
            (corners, pairing)
        })
        .collect();
    let deep = choices.chance(20);
    let mut scene = Scene::new(&parts, |open| {
        let first = if deep {
            open.len() - 1
        } else {
            choices.below(open.len())
        };
        let second = (first + 1 + choices.below(open.len() - 1)) % open.len();
        (first, second)
    });
    // A node may miss the water although a leaf below it does not, or hold a NaN. The walk's own test decides then.
    for _ in 0..choices.below(4) {
        let node = scene.nodes[choices.below(scene.nodes.len())];
        let to = choices.pick(&[f32::NAN, -3.0, 3.0, 1.0, -1.0]);
        // SAFETY: the scene's live node.
        unsafe { (*node).min[choices.below(3)] = to };
    }
    scene.bounds.min[3] = f32::INFINITY;
    scene
}

#[test]
fn the_leaf_calls_are_the_games_without_the_kept_parts_in_its_order() {
    let mut choices = Choices::new(17);
    let (mut taken, mut reached) = (0, 0);
    for case in 0..3000 {
        let scene = random_scene(&mut choices);
        let game = scene.by_game();
        let counters = TriggerWalkCounters::new();
        let (ours, walks) = scene.run(LeverMode::On, &counters);
        let kept = |child: i32| {
            scene
                .pairs
                .iter()
                .zip(&scene.algorithms)
                .any(|(pair, algorithm)| {
                    // SAFETY: the scene's live algorithm.
                    pair.child == child
                        && unsafe { holds_point(pair.algorithm, CONVEX_VTABLE) }
                        && algorithm.points() == 1
                })
        };
        if walks == 0 {
            let rest: Vec<i32> = game.into_iter().filter(|&child| !kept(child)).collect();
            assert_eq!(ours, rest, "case {case}");
            assert_eq!(counters.walks.get(), 1);
            assert_eq!(counters.reached.get(), rest.len() as u64);
            taken += 1;
            reached += rest.len();
        } else {
            assert_eq!(ours, game, "case {case}");
        }
        let checked = TriggerWalkCounters::new();
        assert_eq!(scene.run(LeverMode::Check, &checked), (scene.by_game(), 1));
        assert_eq!(checked.equal.get(), u64::from(walks == 0), "case {case}");
        assert_eq!(checked.differed.get(), 0, "case {case}");
    }
    assert!(
        taken > 2000 && reached > 5000,
        "{taken} walks, {reached} parts"
    );
}

#[test]
fn off_walks_as_the_game_does() {
    let counters = TriggerWalkCounters::new();
    let (seen, walks) = scene(4, &[(IN, Pairing::NoPoint)]).run(LeverMode::Off, &counters);
    assert_eq!((seen.len(), walks), (5, 1));
    assert_eq!(counters.snapshot(), TriggerWalkCounters::new().snapshot());
}

#[test]
fn a_creation_with_every_part_kept_calls_no_leaf() {
    let counters = TriggerWalkCounters::new();
    let scene = scene(9, &[]);
    assert_eq!(scene.run(LeverMode::On, &counters), (Vec::new(), 0));
    assert_eq!(counters.kept.get(), 9);
}

#[test]
fn anything_but_a_creation_with_points_against_the_water_goes_to_the_game() {
    let cases: [Case; 6] = [
        ("a distance query", |scene| scene.threshold = 0.1),
        ("a NaN threshold", |scene| scene.threshold = f32::NAN),
        ("a character", |scene| scene.other_vtable = CHARACTER_VTABLE),
        ("a solid body", |scene| scene.other_flags = 0),
        ("a trigger made of parts", |scene| {
            scene.creation_flags = NO_CONTACT_RESPONSE;
        }),
        ("no point left", |scene| {
            scene
                .algorithms
                .iter_mut()
                .for_each(|algorithm| algorithm.set_points(0));
        }),
    ];
    for (what, change) in cases {
        let mut scene = scene(4, &[(IN, Pairing::NoPoint)]);
        assert_eq!(scene.plan(), Plan::Ready { kept: 4 }, "{what}");
        change(&mut scene);
        assert_eq!(scene.plan(), Plan::NotOurs, "{what}");
        let counters = TriggerWalkCounters::new();
        assert_eq!(
            scene.run(LeverMode::On, &counters),
            (scene.by_game(), 1),
            "{what}"
        );
        assert_eq!(counters.snapshot(), TriggerWalkCounters::new().snapshot());
    }
}

#[test]
fn fewer_kept_parts_than_others_go_to_the_game() {
    let others = [(OUT, Pairing::None); 4];
    assert_eq!(scene(4, &others).plan(), Plan::Ready { kept: 4 });
    let few = scene(3, &others);
    assert_eq!(few.plan(), Plan::FewKept);
    let counters = TriggerWalkCounters::new();
    assert_eq!(few.run(LeverMode::On, &counters), (few.by_game(), 1));
    assert_eq!(counters.few_kept.get(), 1);
}

#[test]
fn parts_pairs_and_nodes_that_do_not_hang_together_go_to_the_game() {
    let cases: [Case; 5] = [
        ("a pair of a part beyond the last", |scene| {
            scene.pair(5, Pairing::NoPoint)
        }),
        ("a pair of a negative part", |scene| {
            scene.pair(-1, Pairing::NoPoint)
        }),
        ("no leaf", |scene| scene.children[4].leaf = ptr::null()),
        ("another part's leaf", |scene| {
            scene.children[4].leaf = scene.children[0].leaf
        }),
        ("a leaf outside the tree", |scene| {
            // SAFETY: the scene's live leaf.
            unsafe { (*scene.nodes[4]).parent = ptr::null() };
        }),
    ];
    for (what, change) in cases {
        let mut scene = scene(4, &[(IN, Pairing::NoPoint)]);
        change(&mut scene);
        assert_eq!(scene.plan(), Plan::Odd, "{what}");
        let counters = TriggerWalkCounters::new();
        assert_eq!(
            scene.run(LeverMode::On, &counters),
            (scene.by_game(), 1),
            "{what}"
        );
        assert_eq!(counters.odd.get(), 1);
    }
}

#[test]
fn a_leaf_may_lie_as_deep_as_a_path_has_bits_and_no_deeper() {
    // Each join puts the open node beside one more leaf, so the first two leaves end up at the full depth of the tree.
    let chain = |parts: usize| {
        let mut all = vec![(boxed(IN), Pairing::Kept); parts];
        all[0].1 = Pairing::NoPoint;
        all[1].1 = Pairing::NoPoint;
        Scene::new(&all, |open| {
            if open.len() == parts {
                (0, 1)
            } else {
                (0, open.len() - 1)
            }
        })
    };
    let deepest = chain(129);
    assert_eq!(deepest.plan(), Plan::Ready { kept: 127 });
    let counters = TriggerWalkCounters::new();
    let game: Vec<i32> = deepest
        .by_game()
        .into_iter()
        .filter(|&child| child < 2)
        .collect();
    assert_eq!(deepest.run(LeverMode::On, &counters), (game, 0));
    assert_eq!(chain(130).plan(), Plan::Odd);
}

#[test]
fn check_mode_counts_another_order_and_a_point_the_walk_dropped() {
    let scene = scene(4, &[(IN, Pairing::NoPoint), (IN, Pairing::NoPoint)]);
    let differed = || {
        let counters = TriggerWalkCounters::new();
        assert_eq!(scene.run(LeverMode::Check, &counters).0.len(), 6);
        assert_eq!(counters.equal.get() + counters.differed.get(), 1);
        counters.differed.get() == 1
    };
    assert!(!differed());
    FIRST_CHILD_FIRST.set(true);
    assert!(differed());
    FIRST_CHILD_FIRST.set(false);
    LEAF_DOES.set(LeafDoes::Drops(scene.algorithms[0].pointer()));
    assert!(differed());
}

#[test]
fn a_walk_inside_a_leaf_call_keeps_its_own_record() {
    let inner = scene(3, &[(IN, Pairing::NoPoint)]);
    let outer = scene(5, &[(IN, Pairing::NoPoint), (IN, Pairing::OtherClass)]);
    LEAF_DOES.set(LeafDoes::Walks(&inner));
    let counters = TriggerWalkCounters::new();
    let (seen, walks) = outer.run(LeverMode::Check, &counters);
    assert_eq!((seen.len(), walks), (7, 1));
    assert_eq!((counters.equal.get(), counters.differed.get()), (1, 0));
}
