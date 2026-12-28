use std::ptr;

use super::*;
use crate::game::bullet::dbvt::DbvtNode;

/// The game's insertleaf, written after its code: the walk by arithmetic, the new node, then the boxes above it.
unsafe extern "C-unwind" fn model(tree: *mut Tree, root: *mut DbvtNode, leaf: *mut DbvtNode) {
    // SAFETY: the test's own tree and leaves.
    unsafe {
        if (*tree).root.is_null() {
            (*tree).root = leaf;
            (*leaf).parent = ptr::null();
            return;
        }
        let sum = |node: *const DbvtNode, axis: usize| (*node).max[axis] + (*node).min[axis];
        let far = |node: *const DbvtNode| {
            let [x, y, z, w] = [0, 1, 2, 3].map(|axis| (sum(node, axis) - sum(leaf, axis)).abs());
            (x + z) + (y + w)
        };
        let mut beside = root;
        while !(*beside).children[1].is_null() {
            let [first, second] = (*beside).children;
            beside = (*beside).children[usize::from(far(second) <= far(first))].cast_mut();
        }
        let above = (*beside).parent.cast_mut();
        let node = Box::into_raw(Box::new(DbvtNode::new([0.0; 4], [0.0; 4], [beside, leaf])));
        (*node).parent = above;
        (*beside).parent = node;
        (*leaf).parent = node;
        if above.is_null() {
            (*tree).root = node;
        } else {
            let at = usize::from((*above).children[1] == beside.cast_const());
            (*above).children[at] = node;
        }
        let mut node = node;
        while !node.is_null() {
            let [first, second] = (*node).children;
            for axis in 0..4 {
                (*node).min[axis] = (*first).min[axis].min((*second).min[axis]);
                (*node).max[axis] = (*first).max[axis].max((*second).max[axis]);
            }
            node = (*node).parent.cast_mut();
        }
    }
}

/// Inserts the leaf beside the first leaf of the tree, whatever place the game would choose.
unsafe extern "C-unwind" fn elsewhere(tree: *mut Tree, root: *mut DbvtNode, leaf: *mut DbvtNode) {
    // SAFETY: as for `model`.
    unsafe {
        let mut first = root;
        while !first.is_null() && !(*first).children[1].is_null() {
            first = (*first).children[0].cast_mut();
        }
        model(tree, first, leaf);
    }
}

fn leaves(count: usize) -> Vec<[f32; 3]> {
    // Rows of blocks with a step in them, like a hull.
    (0..count)
        .map(|at| {
            [
                (at / 9) as f32 * 0.25,
                (at % 9) as f32 * 0.25,
                (at % 7 / 3) as f32,
            ]
        })
        .collect()
}

/// Builds a tree from `places` and returns each leaf's number and depth, in the order of a walk.
fn build(
    game: InsertLeafFn,
    mode: LeverMode,
    counters: &TreeInsertCounters,
    places: &[[f32; 3]],
) -> Vec<(usize, usize)> {
    let mut tree = Tree {
        root: ptr::null_mut(),
    };
    for (number, [x, y, z]) in places.iter().enumerate() {
        let leaf = DbvtNode::new(
            [x - 0.04, y - 0.04, z - 0.04, 0.0],
            [x + 0.29, y + 0.29, z + 0.29, 0.0],
            [ptr::without_provenance(number + 1), ptr::null()],
        );
        let root = tree.root;
        // SAFETY: the test's own tree, one of its nodes and a new leaf.
        unsafe {
            insert(
                game,
                mode,
                counters,
                &raw mut tree,
                root,
                Box::into_raw(Box::new(leaf)),
            )
        };
    }
    let (mut order, mut open) = (Vec::new(), vec![(tree.root, 0)]);
    while let Some((node, depth)) = open.pop() {
        // SAFETY: a node of the test's tree, and each is freed once.
        let node = unsafe { Box::from_raw(node) };
        let [first, second] = node.children;
        if second.is_null() {
            order.push((first.addr(), depth));
        } else {
            open.extend([first, second].map(|child| (child.cast_mut(), depth + 1)));
        }
    }
    order
}

#[test]
fn the_tree_is_the_one_the_game_builds() {
    let places = leaves(900);
    let counters = TreeInsertCounters::new();
    let games = build(model, LeverMode::Off, &counters, &places);
    assert_eq!(counters.leaves.get(), 0);
    let ours = build(model, LeverMode::On, &counters, &places);
    assert_eq!(ours, games);
    assert_eq!(ours.len(), places.len());
    assert_eq!(counters.leaves.get(), 899);
}

#[test]
fn check_mode_leaves_the_walk_to_the_game_and_counts_every_other_place() {
    let places = leaves(300);
    let counters = TreeInsertCounters::new();
    build(model, LeverMode::Check, &counters, &places);
    assert_eq!((counters.equal.get(), counters.differed.get()), (299, 0));
    assert!(counters.levels.get() > 299);

    let counters = TreeInsertCounters::new();
    build(elsewhere, LeverMode::Check, &counters, &places);
    assert_eq!(counters.equal.get() + counters.differed.get(), 299);
    assert!(counters.differed.get() > 100);
}

#[test]
fn a_tie_goes_to_the_second_child_and_a_nan_to_the_first() {
    let end = ptr::null();
    let node = |x: f32| DbvtNode::new([x - 1.0; 4], [x + 1.0; 4], [end, end]);
    let (first, second) = (node(-2.0), node(2.0));
    let mut root = DbvtNode::new([-3.0; 4], [3.0; 4], [&raw const first, &raw const second]);
    // SAFETY: the test's three nodes.
    let place = |x: f32, root: *mut DbvtNode| unsafe { walk(root, &node(x)) }.0.cast_const();
    let root = &raw mut root;
    assert_eq!(place(0.0, root), &raw const second);
    assert_eq!(place(-0.5, root), &raw const first);
    assert_eq!(place(f32::NAN, root), &raw const first);
}
