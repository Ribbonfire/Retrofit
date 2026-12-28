//! Finds the place of a new leaf in Bullet's AABB trees without a memory stall at every level.
//!
//! Placing or removing one block makes the game rebuild the body's two compound shapes and insert every part into an
//! AABB tree again. The parts come in rows, so on a big creation the tree is 20 to 50 levels deep. The game picks the
//! nearer child of each level by arithmetic, and the processor has to wait for both children's boxes before it knows
//! which ones to load next. With a branch it predicts the choice, mostly correctly, and loads the lower levels in the
//! meantime.
//!
//! The lever takes over the call of insertleaf in btDbvt::insert. It walks down with the game's own arithmetic and then
//! calls the game's insertleaf with the leaf it found as the root. A walk that starts at a leaf ends at once, so the
//! game only creates and links the new node. The resulting tree is identical.
//!
//! In check mode the game walks from the real root, and the leaf it stops at is compared with ours.
//!
//! Nothing here logs: each call bumps counters in `stats`, and the log writer thread reports them.

use std::arch::asm;
use std::arch::x86_64::{
    __m128, _mm_add_ps, _mm_add_ss, _mm_and_ps, _mm_castsi128_ps, _mm_comile_ss, _mm_loadu_ps,
    _mm_movehl_ps, _mm_set1_epi32, _mm_shuffle_ps, _mm_sub_ps,
};
use std::mem;
use std::sync::OnceLock;

use crate::config::LeverMode;
use crate::game::build::TreeInsertSites;
use crate::game::bullet::dbvt::{DbvtNode, InsertLeafFn, Tree};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::call;
use crate::speed_up;
use crate::stats::{self, TreeInsertCounters};

#[cfg(test)]
mod tests;

struct Hook {
    insert_leaf: InsertLeafFn,
    mode: LeverMode,
}

// Set once, before the call reaches the detour.
static HOOK: OnceLock<Hook> = OnceLock::new();

/// Retargets btDbvt::insert's call of insertleaf to the detour, which `_pinned` keeps loaded for good. `mode` is on or
/// check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no world runs yet, so no thread runs the call while
/// it is rewritten (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &TreeInsertSites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let place = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let function = place(sites.insert_leaf.rva)?;
    let site = place(sites.insert_leaf_call.rva)?;
    // SAFETY: discovery matched the function's whole body, and with it the arguments it takes.
    let insert_leaf = unsafe { mem::transmute::<usize, InsertLeafFn>(function) };
    HOOK.set(Hook { insert_leaf, mode })
        .map_err(|_| InstallError::AlreadyInstalled)?;
    let detour: InsertLeafFn = detour;
    // SAFETY: the caller's contract. The detour has the signature of the function it replaces.
    unsafe { call::retarget(site as *mut u8, function, detour as usize) }
        .map_err(InstallError::at("btDbvt::insert"))
}

// # Safety
// Called where the game calls insertleaf, with its arguments.
unsafe extern "C-unwind" fn detour(tree: *mut Tree, root: *mut DbvtNode, leaf: *mut DbvtNode) {
    // Set before the call was retargeted.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the game's own arguments.
    unsafe {
        insert(
            hook.insert_leaf,
            speed_up::lever(hook.mode),
            &stats::TREE_INSERT,
            tree,
            root,
            leaf,
        );
    }
}

/// Inserts `leaf` into `tree` below `root`.
///
/// # Safety
/// These are the arguments for the game's insertleaf, which `game` is: a live tree that nothing else touches during the
/// call, one of its nodes, or null for an empty tree, and a live leaf that is in no tree.
unsafe fn insert(
    game: InsertLeafFn,
    mode: LeverMode,
    counters: &TreeInsertCounters,
    tree: *mut Tree,
    root: *mut DbvtNode,
    leaf: *mut DbvtNode,
) {
    // SAFETY: the caller's contract.
    unsafe {
        // The first leaf becomes the root, so there is nothing to walk.
        if mode == LeverMode::Off || (*tree).root.is_null() || root.is_null() {
            return game(tree, root, leaf);
        }
        counters.leaves.bump();
        let (beside, levels) = walk(root, &*leaf);
        if mode == LeverMode::On {
            return game(tree, beside, leaf);
        }
        game(tree, root, leaf);
        counters.levels.add(levels);
        // The game puts a new node in place of the leaf it stopped at. That leaf becomes its first child.
        let stopped_at = (*(*leaf).parent).children[0];
        if stopped_at == beside.cast_const() {
            counters.equal.bump();
        } else {
            counters.differed.bump();
        }
    }
}

/// Returns the leaf below `root` where the game's walk for `leaf` ends, and the number of levels walked.
///
/// # Safety
/// `root` is a node of a tree that nothing changes during the call.
unsafe fn walk(root: *mut DbvtNode, leaf: &DbvtNode) -> (*mut DbvtNode, u64) {
    let (mut node, mut levels) = (root, 0);
    let middle = doubled_middle(leaf);
    loop {
        // SAFETY: a node of the tree: the root, or a child of a node that has two.
        let [first, second] = unsafe { (*node).children };
        if second.is_null() {
            return (node, levels);
        }
        levels += 1;
        // SAFETY: an inner node's children are nodes.
        let (to_first, to_second) =
            unsafe { (distance(&*first, middle), distance(&*second, middle)) };
        // SAFETY: SSE is part of every x86-64 processor. The compare is false for a NaN, for which the game also takes
        // the first child.
        let second_is_nearer = unsafe { _mm_comile_ss(to_second, to_first) } != 0;
        if second_is_nearer {
            // An empty asm block, which the compiler may not run before the choice is made. Without it the branch could
            // be turned back into arithmetic and bring back the wait.
            // SAFETY: the block has no instructions.
            unsafe { asm!("", options(nomem, nostack, preserves_flags)) };
            node = second.cast_mut();
        } else {
            node = first.cast_mut();
        }
    }
}

fn doubled_middle(node: &DbvtNode) -> __m128 {
    // SAFETY: SSE is part of every x86-64 processor, and each pointer has four floats behind it.
    unsafe {
        _mm_add_ps(
            _mm_loadu_ps(node.max.as_ptr()),
            _mm_loadu_ps(node.min.as_ptr()),
        )
    }
}

/// The Manhattan distance from the centre of `node`'s box to `middle`, both doubled. All four lanes are summed, in the
/// game's order.
fn distance(node: &DbvtNode, middle: __m128) -> __m128 {
    let apart = doubled_middle(node);
    // SAFETY: SSE and SSE2 are part of every x86-64 processor.
    unsafe {
        let without_sign = _mm_castsi128_ps(_mm_set1_epi32(i32::MAX));
        let apart = _mm_and_ps(_mm_sub_ps(apart, middle), without_sign);
        let halves = _mm_add_ps(apart, _mm_movehl_ps(apart, apart));
        _mm_add_ss(halves, _mm_shuffle_ps::<1>(halves, halves))
    }
}
