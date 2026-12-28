//! Bullet's vectors and matrices, and the fields every collision shape starts with.

use std::mem::offset_of;

/// Three basis rows, then the position.
pub type Matrix = [[f32; 4]; 4];

/// A 16-byte aligned value, as Bullet stores its vectors and transforms.
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
pub struct Aligned<T>(pub T);

/// `getAabb(transform, least, most)`, with `this` first.
pub type BoundsFn = unsafe extern "C-unwind" fn(
    *const CollisionShape,
    *const Aligned<Matrix>,
    *mut Aligned<[f32; 4]>,
    *mut Aligned<[f32; 4]>,
);

/// `btCollisionShape`'s vtable, up to getAabb.
#[repr(C)]
pub struct ShapeTable {
    _first: usize,
    pub bounds: BoundsFn,
}

/// `btCollisionShape`, up to its type.
#[repr(C)]
pub struct CollisionShape {
    pub table: *const ShapeTable,
    pub kind: i32,
}

/// `BOX_SHAPE_PROXYTYPE`.
pub const BOX: i32 = 0;
/// `COMPOUND_SHAPE_PROXYTYPE`, the type of a creation's shape.
pub const COMPOUND: i32 = 31;

const _: () = {
    assert!(offset_of!(ShapeTable, bounds) == 0x08);
    assert!(offset_of!(CollisionShape, kind) == 0x08);
};

#[cfg(test)]
impl ShapeTable {
    pub fn of(bounds: BoundsFn) -> Self {
        Self { _first: 0, bounds }
    }
}
