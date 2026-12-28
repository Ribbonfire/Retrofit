//! Bullet's compound shape and the collision algorithm for it, with what the algorithm's processCollision passes to the
//! walk of the compound's AABB tree against another body's box.
//!
//! The layout was read from processCollision, the walk, the walk's leaf function, btCompoundShape::addChildShape and
//! btDbvt::insert, whose digests cover the field offsets.

use std::ffi::c_void;
use std::mem::offset_of;

use super::AlignedArray;
use super::contact::ObjectWrapper;
use super::convex::ConvexAlgorithm;
use super::dbvt::{Bounds, DbvtNode};
use crate::game::buoyancy::{Matrix, ShapeTable};

/// `btCollisionShape`, up to its type.
#[repr(C)]
pub struct CollisionShape {
    pub table: *const ShapeTable,
    pub kind: i32,
}

/// `BOX_SHAPE_PROXYTYPE`, the type of a box.
pub const BOX: i32 = 0;

/// `btCompoundShapeChild`: its transform, its shape, and its leaf in the compound's tree.
#[repr(C)]
pub struct Child {
    /// The child's transform in the compound, laid out like `contact::place`.
    pub place: Matrix,
    pub shape: *const c_void,
    _type_and_margin: [u8; 8],
    pub leaf: *const DbvtNode,
    _padding: usize,
}

/// `btCompoundShape`, up to its revision.
#[repr(C)]
pub struct CompoundShape {
    _head: [u8; 0x20],
    pub children: AlignedArray<Child>,
    _middle: [u8; 0x28],
    /// Goes up with every change to the children.
    pub revision: i32,
}

/// `btSimplePair`: a child's index and the algorithm that collides it with the other body, or null.
#[repr(C)]
pub struct ChildPair {
    pub child: i32,
    _other: i32,
    pub algorithm: *const ConvexAlgorithm,
}

/// `btHashedSimplePairCache`, up to its pairs.
#[repr(C)]
pub struct PairCache {
    _vtable: usize,
    pub pairs: AlignedArray<ChildPair>,
}

/// `btManifoldResult`, up to its closest-point threshold, which is 0 in a world step and larger in a distance query.
#[repr(C)]
pub struct ManifoldResult {
    _head: [u8; 0x30],
    pub threshold: f32,
}

/// `btCompoundLeafCallback`, as processCollision fills it for one pair of bodies.
#[repr(C)]
pub struct LeafCallback {
    pub compound: *const ObjectWrapper,
    pub other: *const ObjectWrapper,
    pub dispatcher: *const c_void,
    pub info: *const c_void,
    pub result: *const ManifoldResult,
    pub pairs: *const PairCache,
}

/// `btCompoundCollisionAlgorithm`, up to the shape revision its child algorithms were made for.
#[repr(C)]
pub struct CompoundAlgorithm {
    _head: [u8; 0x30],
    /// The compound is the second body.
    pub swapped: bool,
    _shared: [u8; 0x17],
    pub pairs: *const PairCache,
    _middle: [u8; 0x20],
    pub revision: i32,
}

/// `processCollision(body0Wrap, body1Wrap, dispatchInfo, resultOut)`, with `this` first.
pub type ProcessFn = unsafe extern "C-unwind" fn(
    algorithm: *mut CompoundAlgorithm,
    wrapper0: *const ObjectWrapper,
    wrapper1: *const ObjectWrapper,
    info: *const c_void,
    result: *mut c_void,
);
/// `getAllContactManifolds(manifoldArray)`, with `this` first.
pub type ManifoldsFn =
    unsafe extern "C-unwind" fn(algorithm: *mut CompoundAlgorithm, manifolds: *mut c_void);

/// `btDbvt::collideTVNoStackAlloc`: the tree, its root, the other body's box in the compound's frame, a stack for the
/// walk to use, and the callback.
pub type WalkFn = unsafe extern "C-unwind" fn(
    tree: *const c_void,
    root: *const DbvtNode,
    bounds: *const Bounds,
    stack: *mut c_void,
    callback: *const LeafCallback,
);
/// `btCompoundLeafCallback::ProcessChildShape`: the callback, a child's shape and its index.
pub type LeafFn = unsafe extern "C-unwind" fn(*const LeafCallback, *const c_void, i32);

const _: () = {
    assert!(size_of::<Child>() == 0x60);
    assert!(offset_of!(Child, shape) == 0x40);
    assert!(offset_of!(Child, leaf) == 0x50);
    // The array's size is at +0x24 and its data at +0x30.
    assert!(offset_of!(CompoundShape, children) == 0x20);
    assert!(offset_of!(CompoundShape, revision) == 0x68);
    assert!(offset_of!(CollisionShape, kind) == 0x08);
    assert!(size_of::<ChildPair>() == 0x10);
    assert!(offset_of!(ChildPair, algorithm) == 0x08);
    assert!(offset_of!(PairCache, pairs) == 0x08);
    assert!(offset_of!(ManifoldResult, threshold) == 0x30);
    assert!(offset_of!(CompoundAlgorithm, swapped) == 0x30);
    assert!(offset_of!(CompoundAlgorithm, pairs) == 0x48);
    assert!(offset_of!(CompoundAlgorithm, revision) == 0x70);
    assert!(offset_of!(LeafCallback, result) == 0x20);
    assert!(offset_of!(LeafCallback, pairs) == 0x28);
};
