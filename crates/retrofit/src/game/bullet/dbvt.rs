//! Bullet's dynamic AABB tree as the speed-ups read it: the tree and its nodes, insertleaf, the transform between two
//! trees, and the signatures of the traversal and its leaf callback.
//!
//! The layout was read from the traversal and from insertleaf, whose digests cover the field offsets.

use std::ffi::c_void;
use std::mem::offset_of;

/// `btDbvtNode`: its box, its parent and two children. A leaf's second child is null and its first holds the leaf's
/// data, the compound's child index in its low 32 bits.
#[repr(C, align(16))]
pub struct DbvtNode {
    /// x, y, z and a lane the traversal ignores.
    pub min: [f32; 4],
    pub max: [f32; 4],
    pub parent: *const DbvtNode,
    pub children: [*const DbvtNode; 2],
}

/// `btDbvt`, up to its root, which is null while the tree is empty.
#[repr(C)]
pub struct Tree {
    pub root: *mut DbvtNode,
}

/// insertleaf: the tree, the node to start from and the new leaf. It walks down to a leaf, always to the child whose
/// centre is nearer, and puts a new node there with both leaves as its children.
pub type InsertLeafFn = unsafe extern "C-unwind" fn(*mut Tree, *mut DbvtNode, *mut DbvtNode);

/// A box as Bullet passes it: x, y, z and a lane no test reads.
#[repr(C, align(16))]
pub struct Bounds {
    pub min: [f32; 4],
    pub max: [f32; 4],
}

impl DbvtNode {
    /// Whether the node's box and `bounds` overlap in x, y and z. As in the game's walk, the test looks for an axis
    /// where one box ends before the other starts, so a NaN never separates the boxes.
    pub fn overlaps(&self, bounds: &Bounds) -> bool {
        !(0..3).any(|axis| bounds.max[axis] < self.min[axis] || self.max[axis] < bounds.min[axis])
    }
}

#[cfg(test)]
impl DbvtNode {
    pub fn new(min: [f32; 4], max: [f32; 4], children: [*const DbvtNode; 2]) -> Self {
        Self {
            min,
            max,
            parent: std::ptr::null(),
            children,
        }
    }
}

/// `btTransform`: three basis rows of four floats, then the origin.
#[repr(C)]
pub struct Transform {
    pub basis: [[f32; 4]; 3],
    pub origin: [f32; 4],
}

/// The traversal. Takes both trees' roots, tree 1's transform into tree 0's frame, the leaf callback's state and the
/// distance threshold (the fifth argument, on the stack).
pub type TraverseFn = unsafe extern "C-unwind" fn(
    *const DbvtNode,
    *const DbvtNode,
    *const Transform,
    *mut c_void,
    f32,
);
/// The leaf callback: its state and a leaf of each tree.
pub type LeafFn = unsafe extern "C-unwind" fn(*mut c_void, *const DbvtNode, *const DbvtNode);

const _: () = {
    assert!(offset_of!(DbvtNode, max) == 0x10);
    assert!(offset_of!(DbvtNode, parent) == 0x20);
    assert!(offset_of!(DbvtNode, children) == 0x28);
    assert!(offset_of!(Bounds, max) == 0x10);
    assert!(offset_of!(Transform, origin) == 0x30);
};
