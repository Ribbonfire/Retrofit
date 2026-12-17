//! Bullet's dynamic AABB tree as the narrowphase's tree-pair traversal reads it: node boxes and children, the
//! transform between the two trees, and the traversal and leaf callback signatures.
//!
//! The layout was read from the traversal, whose digest covers its field offsets.

use std::ffi::c_void;
use std::mem::offset_of;

/// `btDbvtNode`: its box, its parent and two children. A leaf's second child is null and its first holds the leaf's
/// data (the compound's child index), which is never read here.
#[repr(C, align(16))]
pub struct DbvtNode {
    /// x, y, z and a lane the traversal ignores.
    pub min: [f32; 4],
    pub max: [f32; 4],
    _parent: *mut DbvtNode,
    pub children: [*const DbvtNode; 2],
}

#[cfg(test)]
impl DbvtNode {
    pub fn new(min: [f32; 4], max: [f32; 4], children: [*const DbvtNode; 2]) -> Self {
        Self {
            min,
            max,
            _parent: std::ptr::null_mut(),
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
    assert!(offset_of!(DbvtNode, children) == 0x28);
    assert!(offset_of!(Transform, origin) == 0x30);
};
