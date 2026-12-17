//! Helpers for the tree-pair tests: trees of nodes, transforms, and the game's traversal as a scalar model written
//! operation by operation from its disassembly (the function at 0x11010e0): pop a pair, test it, then push its
//! children's pairs in the game's order or call the leaf callback.

use std::ffi::c_void;
use std::ptr;

use super::Lever;
use super::check;
use super::traverse::LeafPair;
use super::{Call, Game};
use crate::game::bullet::dbvt::{DbvtNode, Transform};
use crate::hooks::optimization::test_choices::Choices;

/// Nodes at stable addresses: the capacity is fixed up front.
pub struct Forest {
    nodes: Vec<DbvtNode>,
}

impl Forest {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            nodes: Vec::with_capacity(capacity),
        }
    }

    pub fn node(
        &mut self,
        min: [f32; 3],
        max: [f32; 3],
        children: [*const DbvtNode; 2],
    ) -> *const DbvtNode {
        assert!(
            self.nodes.len() < self.nodes.capacity(),
            "the forest would move its nodes"
        );
        // The fourth lane holds what the game never reads: an inverted box, which fails any lane that tests it.
        self.nodes.push(DbvtNode::new(
            [min[0], min[1], min[2], f32::INFINITY],
            [max[0], max[1], max[2], f32::NEG_INFINITY],
            children,
        ));
        // Taken from the buffer rather than from a reference to the node, so `scramble`'s writes leave it valid.
        // SAFETY: the node just pushed, within the buffer.
        unsafe { self.nodes.as_ptr().add(self.nodes.len() - 1) }
    }

    /// Sets one of x, y, z of one node's min or max to `value`, the node and the lane chosen at random.
    pub fn scramble(&mut self, choices: &mut Choices, value: f32) {
        let index = choices.below(self.nodes.len());
        let lane = choices.below(3);
        let to_max = choices.chance(50);
        // SAFETY: a node within the buffer, written through the buffer's own pointer.
        unsafe {
            let node = self.nodes.as_mut_ptr().add(index);
            if to_max {
                (*node).max[lane] = value;
            } else {
                (*node).min[lane] = value;
            }
        }
    }

    /// The leaves below `root`, left first.
    pub fn leaves_under(&self, root: *const DbvtNode) -> Vec<*const DbvtNode> {
        let (mut leaves, mut pending) = (Vec::new(), vec![root]);
        while let Some(node) = pending.pop() {
            // SAFETY: a node of this forest.
            match unsafe { (*node).children } {
                [_, second] if second.is_null() => leaves.push(node),
                [first, second] => pending.extend([second, first]),
            }
        }
        leaves
    }

    /// A balanced tree over `nodes`, each parent's box holding its children's.
    pub fn join(&mut self, mut nodes: Vec<*const DbvtNode>) -> *const DbvtNode {
        assert!(!nodes.is_empty(), "a tree needs a node");
        while nodes.len() > 1 {
            let parents = nodes
                .chunks(2)
                .map(|pair| match *pair {
                    [left, right] => self.parent([left, right]),
                    [single] => single,
                    _ => unreachable!("chunks of two"),
                })
                .collect();
            nodes = parents;
        }
        nodes[0]
    }

    /// `depth` internal nodes, each holding a leaf and the next, all on one box: as deep as a tree gets.
    pub fn chain(&mut self, depth: usize) -> *const DbvtNode {
        let mut rest = self.leaf([-1.0; 3], [1.0; 3]);
        for _ in 0..depth {
            let leaf = self.leaf([-1.0; 3], [1.0; 3]);
            rest = self.parent([leaf, rest]);
        }
        rest
    }

    /// A leaf whose first child holds the compound's child index, as the game's leaves do: an odd address nothing may
    /// read.
    pub fn leaf(&mut self, min: [f32; 3], max: [f32; 3]) -> *const DbvtNode {
        let data = (self.nodes.len() * 2 + 1) as *const DbvtNode;
        self.node(min, max, [data, ptr::null()])
    }

    /// An internal node whose box holds both children's, as Bullet's do.
    pub fn parent(&mut self, children: [*const DbvtNode; 2]) -> *const DbvtNode {
        // SAFETY: nodes of this forest, which stay put.
        let [a, b] = children.map(|child| unsafe { &*child });
        let min = [0, 1, 2].map(|k| a.min[k].min(b.min[k]));
        let max = [0, 1, 2].map(|k| a.max[k].max(b.max[k]));
        self.node(min, max, children)
    }

    /// A random tree of up to `leaves` leaves packed around `center`, about as dense as a compound's blocks; its
    /// internal boxes hold their children's unless `loose`, which gives them boxes of their own.
    pub fn random(
        &mut self,
        choices: &mut Choices,
        leaves: usize,
        center: [f32; 3],
        loose: bool,
    ) -> *const DbvtNode {
        self.random_within(choices, leaves, center, (leaves as f32).cbrt(), loose)
    }

    // Each level places its children within `reach` of its center and gives them a smaller reach, so the leaves end
    // up within about 1.25 `reach` of the root's center.
    fn random_within(
        &mut self,
        choices: &mut Choices,
        leaves: usize,
        center: [f32; 3],
        reach: f32,
        loose: bool,
    ) -> *const DbvtNode {
        if leaves <= 1 || choices.chance(10) {
            let half = [0, 1, 2].map(|_| choices.float(0.05, 1.0));
            let at = center.map(|c| c + choices.float(-0.5, 0.5));
            return self.leaf(
                [0, 1, 2].map(|k| at[k] - half[k]),
                [0, 1, 2].map(|k| at[k] + half[k]),
            );
        }
        let left = 1 + choices.below(leaves - 1);
        let mut child = |count: usize, choices: &mut Choices| {
            let at = center.map(|c| c + choices.float(-reach, reach) * 0.5);
            self.random_within(choices, count, at, reach * 0.6, loose)
        };
        let children = [child(left, choices), child(leaves - left, choices)];
        if loose {
            let half = [0, 1, 2].map(|_| choices.float(0.1, 2.0 * reach));
            let min = [0, 1, 2].map(|k| center[k] - half[k]);
            let max = [0, 1, 2].map(|k| center[k] + half[k]);
            self.node(min, max, children)
        } else {
            self.parent(children)
        }
    }
}

/// A rotation (from a random unit quaternion) and an origin, or any matrix when `skewed`.
pub fn random_transform(choices: &mut Choices, reach: f32, skewed: bool) -> Transform {
    let basis = if skewed {
        [0, 1, 2].map(|_| {
            [
                choices.float(-1.5, 1.5),
                choices.float(-1.5, 1.5),
                choices.float(-1.5, 1.5),
                0.0,
            ]
        })
    } else {
        let q = [0, 1, 2, 3].map(|_| choices.float(-1.0, 1.0));
        let n = q.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-3);
        let [w, x, y, z] = q.map(|v| v / n);
        [
            [
                1.0 - 2.0 * (y * y + z * z),
                2.0 * (x * y - w * z),
                2.0 * (x * z + w * y),
                0.0,
            ],
            [
                2.0 * (x * y + w * z),
                1.0 - 2.0 * (x * x + z * z),
                2.0 * (y * z - w * x),
                0.0,
            ],
            [
                2.0 * (x * z - w * y),
                2.0 * (y * z + w * x),
                1.0 - 2.0 * (x * x + y * y),
                0.0,
            ],
        ]
    };
    let [x, y, z] = [0, 1, 2].map(|_| choices.float(-reach, reach));
    Transform {
        basis,
        origin: [x, y, z, 0.0],
    }
}

/// Node b's box moved into tree 0's frame, as the game computes it: `[min', max']` per lane x, y, z.
pub fn moved(b: &DbvtNode, m: &Transform, t: f32) -> [[f32; 3]; 2] {
    let e = [0, 1, 2].map(|k| (b.max[k] - b.min[k]) * 0.5);
    let c = [0, 1, 2].map(|k| (b.max[k] + b.min[k]) * 0.5);
    let rows = [0, 1, 2].map(|r| {
        let basis = m.basis[r];
        let center = (c[2] * basis[2] + basis[0] * c[0]) + (c[1] * basis[1] + m.origin[r]);
        let extent = (basis[0].abs() * e[0] + basis[1].abs() * e[1]) + basis[2].abs() * e[2];
        ((center - extent) - t, (extent + center) + t)
    });
    [rows.map(|(min, _)| min), rows.map(|(_, max)| max)]
}

/// The game's test of a pair: it fails if, in x, y or z, a.max < min' or max' < a.min.
pub fn passes(a: &DbvtNode, b: &DbvtNode, m: &Transform, t: f32) -> bool {
    let [min, max] = moved(b, m, t);
    !(0..3).any(|k| a.max[k] < min[k] || max[k] < a.min[k])
}

/// What a fake leaf callback works on.
#[derive(Default)]
pub struct State {
    /// Every call of the leaf callback, in order.
    pub leaf_calls: Vec<LeafPair>,
    /// Calls of the game's traversal.
    pub game_calls: usize,
    /// The game's traversal skips its leaf call with this index (a broken traversal for check mode to catch).
    pub skip_leaf: Option<usize>,
    /// The game's traversal makes its leaf call with this index last: the same calls in a different order.
    pub last_leaf: Option<usize>,
    /// Runs once from inside the next leaf call: a traversal call nested in the leaf callback.
    pub nested: Option<Nested>,
}

/// A traversal call made by a leaf callback, and whether our walk stops just before it.
pub struct Nested {
    pub lever: *const Lever<'static>,
    pub call: Call,
    pub stop_first: bool,
}

pub fn game() -> Game {
    Game {
        traverse: game_traverse,
        leaf: leaf_callback,
    }
}

/// A game whose traversal only counts its calls, for trees the game's own loop would read through.
pub fn counting_game() -> Game {
    Game {
        traverse: counting_traverse,
        leaf: leaf_callback,
    }
}

/// The leaf callback: notes the pair in `State`, then runs a nested call if one is set.
///
/// # Safety
/// `state` is a live `State` that nothing else holds a reference to.
pub unsafe extern "C-unwind" fn leaf_callback(
    state: *mut c_void,
    a: *const DbvtNode,
    b: *const DbvtNode,
) {
    // SAFETY: the caller's contract.
    let nested = unsafe {
        let state = &mut *state.cast::<State>();
        state.leaf_calls.push((a, b));
        state.nested.take()
    };
    if let Some(Nested {
        lever,
        call,
        stop_first,
    }) = nested
    {
        // SAFETY: the test keeps the lever alive across the outer call.
        let lever = unsafe { &*lever };
        if stop_first {
            lever
                .stopped
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        // SAFETY: the nested call's arguments are a live forest, transform and state.
        unsafe { lever.run(call) };
    }
}

// The game's traversal, operation by operation, with its leaf call going through check mode's recorder first, as the
// retargeted leaf call does (the note does nothing outside a checked call).
//
// # Safety
// The trees and transform are live; `state` is a live `State`.
unsafe extern "C-unwind" fn game_traverse(
    root0: *const DbvtNode,
    root1: *const DbvtNode,
    transform: *const Transform,
    state: *mut c_void,
    threshold: f32,
) {
    // SAFETY: the caller's contract; the count is read and written before any leaf call.
    let (skip, last) = unsafe {
        let state = &mut *state.cast::<State>();
        state.game_calls += 1;
        (state.skip_leaf, state.last_leaf)
    };
    if root0.is_null() || root1.is_null() {
        return;
    }
    // SAFETY: the caller's contract.
    let m = unsafe { &*transform };
    let leaf_call = |a, b| {
        check::note(a, b);
        // SAFETY: the caller's contract.
        unsafe { leaf_callback(state, a, b) };
    };
    let mut stack = vec![(root0, root1)];
    let mut leaf_index = 0;
    let mut held = None;
    while let Some((a, b)) = stack.pop() {
        // SAFETY: the roots, or children of internal nodes.
        let (a, b) = unsafe { (&*a, &*b) };
        if !passes(a, b, m, threshold) {
            continue;
        }
        let [a0, a1] = a.children;
        let [b0, b1] = b.children;
        match (!a1.is_null(), !b1.is_null()) {
            (true, true) => stack.extend([(a0, b0), (a1, b0), (a0, b1), (a1, b1)]),
            (true, false) => stack.extend([(a0, ptr::from_ref(b)), (a1, ptr::from_ref(b))]),
            (false, true) => stack.extend([(ptr::from_ref(a), b0), (ptr::from_ref(a), b1)]),
            (false, false) => {
                let pair = (ptr::from_ref(a), ptr::from_ref(b));
                if last == Some(leaf_index) {
                    held = Some(pair);
                } else if skip != Some(leaf_index) {
                    leaf_call(pair.0, pair.1);
                }
                leaf_index += 1;
            }
        }
    }
    if let Some((a, b)) = held {
        leaf_call(a, b);
    }
}

// # Safety
// `state` is a live `State`.
unsafe extern "C-unwind" fn counting_traverse(
    _root0: *const DbvtNode,
    _root1: *const DbvtNode,
    _transform: *const Transform,
    state: *mut c_void,
    _threshold: f32,
) {
    // SAFETY: the caller's contract.
    unsafe { (*state.cast::<State>()).game_calls += 1 };
}

/// The game's leaf calls for a call, from the model, outside any checked call.
pub fn game_leaf_calls(
    roots: [*const DbvtNode; 2],
    transform: &Transform,
    threshold: f32,
) -> Vec<LeafPair> {
    let mut state = State::default();
    // SAFETY: live trees and transform, and a live state.
    unsafe {
        game_traverse(
            roots[0],
            roots[1],
            transform,
            (&raw mut state).cast(),
            threshold,
        );
    }
    state.leaf_calls
}
