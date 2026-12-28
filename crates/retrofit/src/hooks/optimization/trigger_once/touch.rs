//! Tells from a single part whether a creation is certain to still touch the water.
//!
//! The trigger scan needs one fact from a pair in the water's list: whether any of its points has a distance below 0.
//! It needs that point's position only for a trigger that also reports the shapes, characters or harvestables in it,
//! and `Pool::of` leaves such a trigger to the game.
//!
//! A pair that is not computed keeps its points, so its call can be skipped while one of them is below 0 and the game
//! would find such a point again. It would while the centre of one of the creation's boxes is inside the water's box,
//! at least `DEEP` from every side: two boxes that share a position overlap, however the creation has turned or moved.
//! `DEEP` is larger than Bullet's breaking threshold of 2 cm, the most by which a point the game kept can be off.
//!
//! That box and a part with a point below 0 are the pair's anchor. They are usually different parts, because the game
//! has a separate algorithm for two boxes and the lever reads only the convex one's points. The game computes a pair
//! that has no anchor, and the deepest box then becomes the new one. Near the surface no box is deep enough, so those
//! pairs stay with the game.

use std::sync::{Mutex, PoisonError};

use crate::game::bullet::AlignedArray;
use crate::game::bullet::compound::{
    Child, ChildPair, CompoundAlgorithm, CompoundShape, ManifoldsFn,
};
use crate::game::bullet::contact::{self, ObjectWrapper};
use crate::game::bullet::ghost::TriggerProxy;
use crate::game::bullet::islands::PersistentManifold;
use crate::game::bullet::shape::{Aligned, BOX, CollisionShape, Matrix};
use crate::game::bullet::{convex, islands};
use crate::game::buoyancy::FindWaterFn;

#[cfg(test)]
pub(super) mod tests;

const DEEP: f32 = 0.05;
/// The most pairs that can have an anchor. One more replaces the oldest, whose pair the game then computes once.
const MOST: usize = 64;
const IDENTITY: Matrix = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0; 4],
];

/// What the lever needs of the game to read its memory.
#[derive(Clone, Copy)]
pub(super) struct Game {
    pub find_water: FindWaterFn,
    /// The address of the global that points at the trigger manager.
    pub triggers: *const usize,
    pub convex_vtable: usize,
}

// SAFETY: the pointer is the address of one of the exe's globals, which any thread may read.
unsafe impl Send for Game {}
// SAFETY: as above.
unsafe impl Sync for Game {}

/// The two parts that prove a pair touches, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Anchor {
    /// The box deep in the water, among the creation's children.
    deep: usize,
    /// The part with a point below 0, among the algorithm's pairs.
    touching: usize,
}

/// A pair, named by its algorithm and its creation's shape. Both addresses can be reused by another pair.
pub(super) type Name = (*const CompoundAlgorithm, *const CompoundShape);

/// The anchors by pair name. Since a name can be reused, on mode treats an anchor as a hint, and `Pair::holds` checks
/// again everything it stands for.
pub(super) struct Anchors(Mutex<Vec<([usize; 2], Anchor)>>);

impl Anchors {
    pub const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    pub fn of(&self, (algorithm, shape): Name) -> Option<Anchor> {
        let anchors = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let name = [algorithm as usize, shape as usize];
        let found = anchors.iter().find(|(of, _)| *of == name);
        found.map(|&(_, anchor)| anchor)
    }

    pub fn set(&self, (algorithm, shape): Name, anchor: Option<Anchor>) {
        let mut anchors = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        anchors.retain(|([of, _], _)| *of != algorithm as usize);
        if let Some(anchor) = anchor {
            if anchors.len() == MOST {
                anchors.remove(0);
            }
            anchors.push(([algorithm as usize, shape as usize], anchor));
        }
    }
}

/// A box-shaped water trigger that reports only which bodies it holds.
struct Pool {
    place: Matrix,
    least: [f32; 4],
    most: [f32; 4],
}

impl Pool {
    // # Safety
    // `water` wraps the ghost of a live water trigger, on a thread that runs the game's code.
    unsafe fn of(game: &Game, water: &ObjectWrapper) -> Option<Self> {
        // SAFETY: the caller's contract: the proxy, the trigger, the shape and the transform live as long as the ghost.
        // The game's lookup reads its trigger lists without a lock, and here it runs beside the physics step. Read in
        // 1.1.0.915, with the same code in 1.1.0.917: a trigger created by a script waits in a separate list
        // (0xa08ef0). Only the world's tick merges those lists and drops a world's own (0xa05e90, 0xa055a0), and it
        // waits for the physics step first.
        unsafe {
            let object = contact::object(water);
            let id = (*islands::user_pointer(object).cast::<TriggerProxy>()).id;
            let trigger = (game.find_water)(*game.triggers, id, false).as_ref()?;
            let shape = contact::shape(water).cast::<CollisionShape>();
            if trigger.ghost.cast() != object || trigger.names != [0; 3] || (*shape).kind != BOX {
                return None;
            }
            // The bounds of a box under the identity transform are the box itself.
            let (mut least, mut most) = (Aligned([0.0; 4]), Aligned([0.0; 4]));
            ((*(*shape).table).bounds)(shape, &Aligned(IDENTITY), &mut least, &mut most);
            Some(Self {
                place: *contact::place(water),
                least: least.0,
                most: most.0,
            })
        }
    }

    /// The distance from a position to the nearest side of the water, if it is inside and at least `DEEP` away.
    fn depth(&self, at: [f32; 3]) -> Option<f32> {
        let [rows @ .., origin] = &self.place;
        let from = [0, 1, 2].map(|axis| at[axis] - origin[axis]);
        let mut depth = f32::INFINITY;
        for axis in 0..3 {
            let along: f32 = rows.iter().zip(from).map(|(row, by)| row[axis] * by).sum();
            for under in [along - self.least[axis], self.most[axis] - along] {
                // Rejects NaN as well.
                if !matches!(under.partial_cmp(&DEEP), Some(order) if order.is_ge()) {
                    return None;
                }
                depth = depth.min(under);
            }
        }
        Some(depth)
    }
}

/// A pair of the water's own list.
pub(super) struct Pair<'a> {
    game: &'a Game,
    pool: Pool,
    place: &'a Matrix,
    algorithm: *const CompoundAlgorithm,
    shape: *const CompoundShape,
}

impl<'a> Pair<'a> {
    /// Returns `None` for a water that has to be left to the game.
    ///
    /// # Safety
    /// `algorithm` collides the live compound `creation` with the ghost of a live water trigger. The caller's thread
    /// runs the game's code. Both hold for as long as the pair is used.
    pub unsafe fn of(
        game: &'a Game,
        algorithm: *const CompoundAlgorithm,
        creation: &'a ObjectWrapper,
        water: &ObjectWrapper,
    ) -> Option<Self> {
        // SAFETY: the caller's contract.
        unsafe {
            Some(Self {
                game,
                pool: Pool::of(game, water)?,
                place: contact::place(creation),
                algorithm,
                shape: contact::shape(creation).cast(),
            })
        }
    }

    /// Whether the game would find the creation touching, and the points it would then read already show that.
    pub fn holds(&self, anchor: Anchor) -> bool {
        // SAFETY: the contract of `of`. While the two revisions are equal, the child algorithms belong to the current
        // shape.
        let (same, children, pairs) = unsafe {
            (
                (*self.algorithm).revision == (*self.shape).revision,
                self.children(),
                self.pairs(),
            )
        };
        same && children
            .get(anchor.deep)
            .is_some_and(|child| self.depth(child).is_some())
            && pairs
                .get(anchor.touching)
                .is_some_and(|pair| self.part_touches(pair))
    }

    /// The deepest box, together with the first part that has a point below 0.
    pub fn deepest(&self) -> Option<Anchor> {
        // SAFETY: the contract of `of`.
        let (children, pairs) = unsafe { (self.children(), self.pairs()) };
        let touching = pairs.iter().position(|pair| self.part_touches(pair))?;
        let boxes = children.iter().enumerate();
        boxes
            .filter_map(|(index, child)| Some((index, self.depth(child)?)))
            .max_by(|(_, one), (_, other)| one.total_cmp(other))
            .map(|(deep, _)| Anchor { deep, touching })
    }

    /// `holds` for check mode, without the test of the touching part. In on mode that part is never recomputed, so its
    /// point stays. In check mode the game does recompute it, and only the other conditions tell how long the calls
    /// would have been skipped.
    pub fn would_hold(&self, anchor: Anchor) -> bool {
        // SAFETY: as for `holds`.
        let (same, children) = unsafe {
            (
                (*self.algorithm).revision == (*self.shape).revision,
                self.children(),
            )
        };
        same && children
            .get(anchor.deep)
            .is_some_and(|child| self.depth(child).is_some())
    }

    /// Whether any point of the pair's manifolds is below 0, which is the trigger scan's own test. Unlike `holds`, this
    /// includes the points between two boxes and those of a nested compound.
    ///
    /// # Safety
    /// `manifolds` is the getAllContactManifolds of the algorithm's class.
    pub unsafe fn touches(&self, manifolds: ManifoldsFn) -> bool {
        // SAFETY: the contract of `of`. The list and its buffer live here, and the game's function only appends to the
        // list.
        unsafe {
            let parts = self.pairs().len();
            let mut room: Vec<*mut PersistentManifold> = Vec::with_capacity(4 * parts + 64);
            let mut list = AlignedArray::lent(&mut room);
            manifolds(self.algorithm.cast_mut(), (&raw mut list).cast());
            islands::elements(&raw const list)
                .iter()
                .any(|&manifold| islands::touches(manifold))
        }
    }

    // The depth of a part's centre, if the part is a box at least `DEEP` under water.
    fn depth(&self, child: &Child) -> Option<f32> {
        // SAFETY: a compound keeps its children's shapes alive.
        if unsafe { (*child.shape.cast::<CollisionShape>()).kind } != BOX {
            return None;
        }
        let [.., [x, y, z, _]] = child.place;
        let [rows @ .., origin] = self.place;
        self.pool.depth(
            [0, 1, 2].map(|axis| {
                rows[axis][0] * x + rows[axis][1] * y + rows[axis][2] * z + origin[axis]
            }),
        )
    }

    fn part_touches(&self, pair: &ChildPair) -> bool {
        // SAFETY: a pair's algorithm is null or lives as long as the pair. Its vtable is compared before the fields of
        // the convex class are read.
        !pair.algorithm.is_null()
            && unsafe {
                convex::vtable_of(pair.algorithm) == self.game.convex_vtable
                    && convex::own_touches(pair.algorithm)
            }
    }

    // # Safety
    // The contract of `of`, and nothing writes the children while they are used.
    unsafe fn children(&self) -> &[Child] {
        // SAFETY: the caller's contract.
        unsafe { islands::elements(&raw const (*self.shape).children) }
    }

    // # Safety
    // As for `children`.
    unsafe fn pairs(&self) -> &[ChildPair] {
        // SAFETY: the caller's contract; the algorithm creates its pair cache together with itself.
        unsafe { islands::elements(&raw const (*(*self.algorithm).pairs).pairs) }
    }
}
