//! Skips the parts of a creation that keep their contact point with the water when the compound's tree is walked.
//!
//! For a creation in the water Bullet's compound algorithm refreshes the manifold of every part, then walks the tree of
//! parts and calls its leaf function for each part whose box overlaps the water's. The leaf function moves the part's
//! transform, computes both shapes' boxes, looks up the pair and calls the pair's algorithm. With `trigger_pairs=on`
//! that call returns at once while the part's manifold still holds a point. On a ship of 17 000 parts that was 15 700
//! of 16 100 parts a tick, and the work before the call was wasted, as was their share of the walk.
//!
//! The walk's only call is retargeted to `walk_detour`. It marks the parts whose own convex-convex manifold holds a
//! point, the ones `trigger_pairs` would answer. Nothing happens to such a part here, whether its box overlaps the
//! water's or not. For every other part the detour tests the leaf and each node above it against the water's box, since
//! the walk reaches a leaf only through nodes that overlap the box. The parts that pass go to the game's leaf function
//! in the walk's order. The walk pops a node's second child before the first, so the order of two leaves is decided at
//! the node where their paths from the root split.
//!
//! The game's walk runs unchanged for anything but a creation against the water, for a distance query, and when the
//! tree is not linked as the game links it. It also runs while fewer parts keep a point than not: the walk then drops
//! most of the tree near its root, and testing each part would cost more. All of this is decided before the first leaf
//! call.
//!
//! Skipping the leaf function leaves no trace for a kept part. The child index it writes into the result is set anew by
//! each algorithm call, and Bullet's child-pair filter, which it reads, is a global that no code in 1.1.0.917 writes.
//!
//! In check mode the game's walk runs with its leaf call retargeted to a recorder. Its leaf calls, less those of the
//! kept parts, are compared with ours, and the kept parts must have as many points after the walk as before it.
//!
//! Nothing here logs: each walk bumps counters in `stats`, and the log writer thread reports them.

use std::cell::Cell;
use std::ffi::c_void;
use std::mem;
use std::sync::OnceLock;

use crate::config::LeverMode;
use crate::game::build::TriggerWalkSites;
use crate::game::bullet::compound::{
    Child, ChildPair, CompoundShape, LeafCallback, LeafFn, WalkFn,
};
use crate::game::bullet::contact;
use crate::game::bullet::convex::{self, ConvexAlgorithm};
use crate::game::bullet::dbvt::{Bounds, DbvtNode};
use crate::game::bullet::islands;
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::call;
use crate::speed_up;
use crate::stats::{self, TriggerWalkCounters};

mod check;
#[cfg(test)]
mod tests;

/// The game's walk and leaf function, and the vtables of its convex-convex algorithm and of the water's proxy.
#[derive(Clone, Copy)]
pub(super) struct Game {
    pub walk: WalkFn,
    pub leaf: LeafFn,
    pub convex_vtable: usize,
    pub water_vtable: usize,
}

/// One walk's arguments, as the game passes them.
#[derive(Clone, Copy)]
pub(super) struct Walk {
    pub tree: *const c_void,
    pub root: *const DbvtNode,
    pub bounds: *const Bounds,
    pub stack: *mut c_void,
    pub callback: *const LeafCallback,
}

impl Walk {
    /// # Safety
    /// The game's arguments for its walk, on its calling thread.
    unsafe fn by_game(&self, game: &Game) {
        // SAFETY: the caller's contract.
        unsafe { (game.walk)(self.tree, self.root, self.bounds, self.stack, self.callback) };
    }
}

/// A part that goes to the game's leaf function.
#[derive(Clone, Copy, Debug)]
pub(super) struct Reached {
    // The path from the root, first turn in the highest bit: 0 for a second child, which the walk pops first.
    path: u128,
    pub child: i32,
    shape: *const c_void,
}

/// The lever's working buffers, kept per thread. They grow to the largest creation the thread has seen. A walk nested
/// in a leaf call finds them taken and works in fresh ones.
#[derive(Default)]
pub(super) struct Scratch {
    kept: Kept,
    reached: Vec<Reached>,
}

/// The parts that keep a point, one bit each.
#[derive(Default)]
pub(super) struct Kept {
    bits: Vec<u64>,
    count: usize,
}

impl Kept {
    // Marks the children of `pairs` that hold a point. Returns false if a pair names a child the compound does not
    // have.
    //
    // # Safety
    // Each pair's algorithm is null or live.
    unsafe fn mark(&mut self, children: usize, pairs: &[ChildPair], convex_vtable: usize) -> bool {
        self.bits.clear();
        self.bits.resize(children.div_ceil(64), 0);
        self.count = 0;
        for pair in pairs {
            let Some(child) = usize::try_from(pair.child)
                .ok()
                .filter(|&child| child < children)
            else {
                return false;
            };
            // SAFETY: the caller's contract.
            if unsafe { holds_point(pair.algorithm, convex_vtable) } {
                let bit = 1 << (child % 64);
                let word = &mut self.bits[child / 64];
                self.count += usize::from(*word & bit == 0);
                *word |= bit;
            }
        }
        true
    }

    pub fn has(&self, child: usize) -> bool {
        self.bits
            .get(child / 64)
            .is_some_and(|word| word & (1 << (child % 64)) != 0)
    }
}

// Whether `trigger_pairs` would answer this algorithm's call against the water: it is convex-convex and its own
// manifold holds a point.
//
// # Safety
// `algorithm` is null or a live collision algorithm.
unsafe fn holds_point(algorithm: *const ConvexAlgorithm, convex_vtable: usize) -> bool {
    // SAFETY: the caller's contract. The vtable identifies the class before any of its fields are read.
    !algorithm.is_null()
        && unsafe {
            convex::vtable_of(algorithm) == convex_vtable && convex::own_points(algorithm) > 0
        }
}

/// What the lever decided about one walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Plan {
    /// `Scratch::reached` holds the walk's leaf calls without the kept parts, of which there are `kept`.
    Ready { kept: usize },
    /// Not a creation against the water, a distance query, or no part keeps a point.
    NotOurs,
    /// Fewer parts keep a point than not.
    FewKept,
    /// The parts, pairs or nodes are not linked as the game links them.
    Odd,
}

/// Plans `walk`. Writes only to `scratch`, nothing of the game's.
///
/// # Safety
/// The game's arguments for its walk, on its calling thread, and nothing writes the tree, the parts or the pairs
/// meanwhile.
pub(super) unsafe fn plan(walk: &Walk, game: &Game, scratch: &mut Scratch) -> Plan {
    // SAFETY: the caller's contract: the callback, its wrappers and its result live as long as the walk.
    let (callback, bounds) = unsafe { (&*walk.callback, &*walk.bounds) };
    // SAFETY: as above.
    let in_reach = unsafe {
        (*callback.result).threshold <= 0.0
            && !contact::no_response(callback.compound)
            && contact::no_response(callback.other)
    };
    if !in_reach || walk.root.is_null() {
        return Plan::NotOurs;
    }
    // SAFETY: the callback's compound wrapper holds a compound, and the digest-checked functions of the game read these
    // arrays the same way.
    let (children, pairs) = unsafe {
        let shape = contact::shape(callback.compound).cast::<CompoundShape>();
        (
            islands::elements(&raw const (*shape).children),
            islands::elements(&raw const (*callback.pairs).pairs),
        )
    };
    // SAFETY: a pair's algorithm lives as long as the pair.
    if !unsafe { scratch.kept.mark(children.len(), pairs, game.convex_vtable) } {
        return Plan::Odd;
    }
    if scratch.kept.count == 0 {
        return Plan::NotOurs;
    }
    // SAFETY: the caller's contract. As in `trigger_pairs`, the proxy is read only once some part has kept a point: the
    // refresh has then followed both objects' user pointers itself this tick.
    if !unsafe { contact::proxy_has_vtable(callback.other, game.water_vtable) } {
        return Plan::NotOurs;
    }
    if scratch.kept.count < children.len() - scratch.kept.count {
        return Plan::FewKept;
    }
    scratch.reached.clear();
    for (index, child) in children.iter().enumerate() {
        if scratch.kept.has(index) {
            continue;
        }
        // SAFETY: a compound with a tree keeps each child's leaf in it.
        match unsafe { path_to(child, index, walk.root, bounds) } {
            Ok(Some(path)) => scratch.reached.push(Reached {
                path,
                child: index as i32,
                shape: child.shape,
            }),
            Ok(None) => {}
            Err(NotLinked) => return Plan::Odd,
        }
    }
    scratch.reached.sort_unstable_by_key(|reached| reached.path);
    Plan::Ready {
        kept: scratch.kept.count,
    }
}

/// The child's leaf is not in the tree the walk starts from, or belongs to another child.
#[derive(Debug)]
struct NotLinked;

// The path from the root to the child's leaf. `None` if the walk does not reach it, because its box or that of a node
// above it does not overlap `bounds`.
//
// # Safety
// The child's leaf is null or a live node, and so are its parents.
unsafe fn path_to(
    child: &Child,
    index: usize,
    root: *const DbvtNode,
    bounds: &Bounds,
) -> Result<Option<u128>, NotLinked> {
    // SAFETY: the caller's contract, for every node read here.
    let read = |node: *const DbvtNode| unsafe { node.as_ref() }.ok_or(NotLinked);
    let mut at = child.leaf;
    let mut node = read(at)?;
    let [data, second] = node.children;
    // The leaf function reads the index from the same 32 bits.
    if !second.is_null() || data as usize as u32 as usize != index {
        return Err(NotLinked);
    }
    let mut path = 0;
    for _ in 0..=u128::BITS {
        if !node.overlaps(bounds) {
            return Ok(None);
        }
        if at == root {
            return Ok(Some(path));
        }
        let parent = read(node.parent)?;
        let turn: u128 = match parent.children {
            [_, second] if second == at => 0,
            [first, _] if first == at => 1,
            _ => return Err(NotLinked),
        };
        path = path >> 1 | turn << (u128::BITS - 1);
        at = node.parent;
        node = parent;
    }
    // Deeper than a path has bits.
    Err(NotLinked)
}

struct Hook {
    game: Game,
    mode: LeverMode,
}

// Set once, before a call reaches the detour or the recorder.
static HOOK: OnceLock<Hook> = OnceLock::new();

thread_local! {
    static SCRATCH: Cell<Scratch> = const {
        Cell::new(Scratch {
            kept: Kept {
                bits: Vec::new(),
                count: 0,
            },
            reached: Vec::new(),
        })
    };
}

/// Retargets the compound algorithm's call of the walk to the detour, which `_pinned` keeps loaded for good. In check
/// mode the walk's leaf call is retargeted to the recorder first. `mode` is on or check, and `trigger_pairs` is on.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no thread runs either call yet (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &TriggerWalkSites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let walk = address(sites.walk.rva)?;
    let leaf = address(sites.leaf.rva)?;
    let walk_call = address(sites.walk_call.rva)?;
    let leaf_call = address(sites.leaf_call.rva)?;
    // SAFETY: each address is the game function discovery found by its reference body, with the type named.
    let game = unsafe {
        Game {
            walk: mem::transmute::<usize, WalkFn>(walk),
            leaf: mem::transmute::<usize, LeafFn>(leaf),
            convex_vtable: address(sites.convex_vtable_rva)?,
            water_vtable: address(sites.water_trigger_vtable_rva)?,
        }
    };
    HOOK.set(Hook { game, mode })
        .map_err(|_| InstallError::AlreadyInstalled)?;
    if mode == LeverMode::Check {
        let recorder: LeafFn = record_leaf;
        // SAFETY: the verified leaf call in the exe's code, which no thread runs yet (the caller's contract); the
        // recorder takes the leaf function's arguments and calls it.
        unsafe { call::retarget(leaf_call as *mut u8, leaf, recorder as usize) }
            .map_err(InstallError::at("the walk's leaf call"))?;
    }
    let detour: WalkFn = walk_detour;
    // SAFETY: as above, for the walk's call; the detour takes the walk's arguments and does its work.
    unsafe { call::retarget(walk_call as *mut u8, walk, detour as usize) }
        .map_err(InstallError::at("the compound's walk"))
}

fn hook() -> &'static Hook {
    // Without the game's functions a creation would touch nothing the walk tests it against.
    HOOK.get().unwrap_or_else(|| std::process::abort())
}

// # Safety
// Called from the compound algorithm's call of the walk, with the walk's arguments.
unsafe extern "C-unwind" fn walk_detour(
    tree: *const c_void,
    root: *const DbvtNode,
    bounds: *const Bounds,
    stack: *mut c_void,
    callback: *const LeafCallback,
) {
    let hook = hook();
    let walk = Walk {
        tree,
        root,
        bounds,
        stack,
        callback,
    };
    // SAFETY: the game's own arguments.
    unsafe {
        run(
            &walk,
            &hook.game,
            speed_up::lever(hook.mode),
            &stats::TRIGGER_WALK,
        );
    }
}

// # Safety
// Called from the walk's leaf call in check mode, with the leaf function's arguments.
unsafe extern "C-unwind" fn record_leaf(
    callback: *const LeafCallback,
    shape: *const c_void,
    child: i32,
) {
    check::note(child);
    // SAFETY: the game's leaf function on its own arguments.
    unsafe { (hook().game.leaf)(callback, shape, child) };
}

/// One walk.
///
/// # Safety
/// The game's arguments for its walk, on its calling thread. In check mode the walk's leaf call has been retargeted to
/// the recorder.
pub(super) unsafe fn run(
    walk: &Walk,
    game: &Game,
    mode: LeverMode,
    counters: &TriggerWalkCounters,
) {
    if mode == LeverMode::Off {
        // SAFETY: the caller's contract.
        unsafe { walk.by_game(game) };
        return;
    }
    let mut scratch = SCRATCH.take();
    // SAFETY: the caller's contract; nothing writes the tree, the parts or the pairs before the walk or a leaf call.
    let plan = unsafe { plan(walk, game, &mut scratch) };
    match plan {
        Plan::Ready { kept } => {
            counters.walks.bump();
            counters.kept.add(kept as u64);
            counters.reached.add(scratch.reached.len() as u64);
        }
        Plan::NotOurs => {}
        Plan::FewKept => counters.few_kept.bump(),
        Plan::Odd => counters.odd.bump(),
    }
    match (plan, mode) {
        (Plan::Ready { .. }, LeverMode::On) => {
            for reached in &scratch.reached {
                // SAFETY: the game's leaf function on its own callback and a child of its compound.
                unsafe { (game.leaf)(walk.callback, reached.shape, reached.child) };
            }
        }
        (Plan::Ready { .. }, _) => {
            // SAFETY: the caller's contract.
            let same = unsafe { check::same_as_game(walk, game, &scratch) };
            if same {
                counters.equal.bump();
            } else {
                counters.differed.bump();
            }
        }
        // SAFETY: the caller's contract; no leaf call has been made.
        _ => unsafe { check::unrecorded(walk, game) },
    }
    SCRATCH.set(scratch);
}
