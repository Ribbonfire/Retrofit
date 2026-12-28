//! The objects that a sensor's sweep through the world (btCollisionWorld::convexSweepTest) reads and writes.
//!
//! The layouts were read from the code of the sensor's look, the sweep's step for one object, the sensor's callback,
//! the broadphase's createProxy and btCollisionObject::setCollisionShape, whose digests cover the offsets.

use std::ffi::c_void;
use std::mem::offset_of;

use super::compound::CollisionShape;
use crate::game::buoyancy::Matrix;

/// `COMPOUND_SHAPE_PROXYTYPE`, the type of a creation's shape.
pub const COMPOUND: i32 = 31;

/// `btBroadphaseProxy`, up to its id.
#[repr(C)]
pub struct Proxy {
    pub object: *const SweptObject,
    pub group: i32,
    pub mask: i32,
    /// The world counts this up for every proxy it creates, so no two proxies of a world share an id.
    pub id: i32,
}

/// `btCollisionObject`, up to its user pointer. Only the fields a sweep reads are named.
#[repr(C)]
pub struct SweptObject {
    pub vtable: usize,
    _alignment: usize,
    pub transform: Matrix,
    _motion: [u8; 0x78],
    pub proxy: *const Proxy,
    pub shape: *const CollisionShape,
    _between: [u8; 0x48],
    pub user_pointer: *const c_void,
}

/// `btCollisionWorld::ConvexResultCallback`'s vtable. Slot 0 is its destructor.
#[repr(C)]
pub struct CallbackVtable {
    pub destroy: usize,
    pub needs_collision: NeedsCollisionFn,
    pub add_result: usize,
}

pub type NeedsCollisionFn = unsafe extern "C-unwind" fn(*const Callback, *const Proxy) -> bool;

/// `btCollisionWorld::ConvexResultCallback`: the fields of a callback that the sweep itself reads.
#[repr(C)]
pub struct Callback {
    pub vtable: *const CallbackVtable,
    /// The fraction of the way at which the nearest hit is, or 1 without a hit.
    pub fraction: f32,
    pub group: i32,
    pub mask: i32,
}

/// The game's `SensorIgnoreShapeConvexResultCallback`.
#[repr(C, align(16))]
pub struct SensorCallback {
    pub base: Callback,
    _alignment: usize,
    pub from: [f32; 4],
    pub to: [f32; 4],
    pub normal: [f32; 4],
    pub point: [f32; 4],
    pub hit: *const SweptObject,
    _padding: usize,
    /// The sensor's own body and its part's index there, which the callback ignores.
    pub own_object: *const SweptObject,
    pub own_shape: i32,
    pub hit_shape: i32,
}

/// `setCollisionShape(shape)`, with `this` first.
pub type SetShapeFn =
    unsafe extern "C-unwind" fn(object: *mut SweptObject, shape: *const CollisionShape);

/// `convexSweepTest(castShape, from, to, resultCallback, allowedCcdPenetration)`, with `this` first.
pub type SweepFn = unsafe extern "C-unwind" fn(
    world: *const c_void,
    shape: *const c_void,
    from: *const Matrix,
    to: *const Matrix,
    callback: *mut Callback,
    penetration: f32,
);

const _: () = {
    assert!(offset_of!(Proxy, id) == 0x10);
    assert!(offset_of!(SweptObject, transform) == 0x10);
    assert!(offset_of!(SweptObject, proxy) == 0xc8);
    assert!(offset_of!(SweptObject, shape) == 0xd0);
    assert!(offset_of!(SweptObject, user_pointer) == 0x120);
    assert!(offset_of!(Callback, fraction) == 8);
    assert!(offset_of!(Callback, mask) == 0x10);
    assert!(offset_of!(SensorCallback, from) == 0x20);
    assert!(offset_of!(SensorCallback, hit) == 0x60);
    assert!(offset_of!(SensorCallback, own_object) == 0x70);
    assert!(offset_of!(SensorCallback, hit_shape) == 0x7c);
    assert!(size_of::<SensorCallback>() == 0x80);
};

#[cfg(test)]
impl SweptObject {
    pub fn new(vtable: usize, transform: Matrix, shape: *const CollisionShape) -> Self {
        Self {
            vtable,
            _alignment: 0,
            transform,
            _motion: [0; 0x78],
            proxy: std::ptr::null(),
            shape,
            _between: [0; 0x48],
            user_pointer: std::ptr::null(),
        }
    }
}

#[cfg(test)]
impl SensorCallback {
    pub fn new(vtable: *const CallbackVtable, own_shape: i32) -> Self {
        Self {
            base: Callback {
                vtable,
                fraction: 1.0,
                group: -1,
                mask: -1,
            },
            _alignment: 0,
            from: [0.0; 4],
            to: [0.0; 4],
            normal: [0.0; 4],
            point: [0.0; 4],
            hit: std::ptr::null(),
            _padding: 0,
            own_object: std::ptr::null(),
            own_shape,
            hit_shape: -1,
        }
    }
}
