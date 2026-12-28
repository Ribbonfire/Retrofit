//! Bullet's island bookkeeping as Scrap Mechanic's exe lays it out: the island manager's active islands, an island's
//! manifold array, a manifold's two bodies, and the body fields that `addManifoldsToIslands` reads and `activate`
//! writes, plus the user pointer.
//!
//! The layout was read from addManifoldsToIslands and its callees. Discovery checks the digests of
//! addManifoldsToIslands, getIsland, needsResponse and activate, which cover their field offsets.

use std::ffi::c_void;
use std::mem::offset_of;
use std::slice;

use super::AlignedArray;

/// `ISLAND_SLEEPING`, a sleeping body's activation state.
pub const ISLAND_SLEEPING: i32 = 2;
/// `CF_KINEMATIC_OBJECT` and `CF_NO_CONTACT_RESPONSE` in a body's collision flags.
pub const KINEMATIC_OBJECT: i32 = 2;
pub const NO_CONTACT_RESPONSE: i32 = 4;

/// `btCollisionObject`, up to the island fields and its user pointer.
#[repr(C)]
pub struct CollisionObject {
    _head: [u8; 0xe8],
    flags: i32,
    island_tag: i32,
    _companion_id: i32,
    _world_array_index: i32,
    activation_state: i32,
    deactivation_time: f32,
    _middle: [u8; 0x20],
    /// `m_userObjectPointer`: the game's physics proxy for the object. Slot 0 of the proxy's vtable returns its
    /// physics type, which the game's contact-processed callback checks (see `bullet::contact`).
    user_pointer: *const c_void,
}

/// `btManifoldPoint`, up to the distance between the two bodies there, which is below 0 where they overlap.
#[repr(C, align(16))]
struct ManifoldPoint {
    _head: [u8; 0x50],
    distance: f32,
    _tail: [u8; 0x7c],
}

/// `btPersistentManifold`, up to its two bodies and its point count (`m_cachedPoints`, which the convex-convex
/// processCollision reads at +0x360; see `bullet::convex`).
#[repr(C)]
pub struct PersistentManifold {
    _head: [u8; 0x10],
    points: [ManifoldPoint; 4],
    body0: *mut CollisionObject,
    body1: *mut CollisionObject,
    cached_points: i32,
}

/// `btSimulationIslandManagerMt::Island`, up to its manifold array.
#[repr(C)]
pub struct Island {
    _head: [u8; 0x20],
    manifolds: AlignedArray<*mut PersistentManifold>,
}

/// `btSimulationIslandManagerMt`, up to its active islands.
#[repr(C)]
pub struct IslandManager {
    _head: [u8; 0x90],
    active_islands: AlignedArray<*mut Island>,
}

/// A `btDispatcher`, through its vtable.
#[repr(C)]
pub struct Dispatcher {
    vtable: *const usize,
}

const _: () = {
    assert!(offset_of!(CollisionObject, flags) == 0xe8);
    assert!(offset_of!(CollisionObject, island_tag) == 0xec);
    assert!(offset_of!(CollisionObject, activation_state) == 0xf8);
    assert!(offset_of!(CollisionObject, deactivation_time) == 0xfc);
    assert!(offset_of!(CollisionObject, user_pointer) == 0x120);
    // The game's trigger scan reads the first point's distance at +0x60 and steps by 0xd0.
    assert!(offset_of!(PersistentManifold, points) + offset_of!(ManifoldPoint, distance) == 0x60);
    assert!(size_of::<ManifoldPoint>() == 0xd0);
    assert!(offset_of!(PersistentManifold, body0) == 0x350);
    assert!(offset_of!(PersistentManifold, body1) == 0x358);
    assert!(offset_of!(PersistentManifold, cached_points) == 0x360);
    assert!(offset_of!(Island, manifolds) == 0x20);
    assert!(offset_of!(IslandManager, active_islands) == 0x90);
};

/// The island manager's vtable slot of addManifoldsToIslands.
pub const ADD_MANIFOLDS_SLOT: u32 = 6;
/// btDispatcher's vtable slots of needsResponse, getNumManifolds, getManifoldByIndexInternal and
/// getInternalManifoldPointer.
pub const NEEDS_RESPONSE_SLOT: u32 = 6;
pub const NUM_MANIFOLDS_SLOT: u32 = 8;
pub const MANIFOLD_BY_INDEX_SLOT: u32 = 9;
pub const MANIFOLD_POINTER_SLOT: u32 = 10;

/// `btSimulationIslandManagerMt::addManifoldsToIslands(btDispatcher*)`, with `this` first.
pub type AddManifoldsFn = unsafe extern "C" fn(*mut IslandManager, *mut Dispatcher);
/// `getIsland(int id)`: the active island with that id, or null.
pub type GetIslandFn = unsafe extern "C" fn(*mut IslandManager, i32) -> *mut Island;
/// `btAlignedAllocInternal(size, alignment)` and `btAlignedFreeInternal(pointer)`.
pub type AlignedAllocFn = unsafe extern "C" fn(usize, i32) -> *mut c_void;
pub type AlignedFreeFn = unsafe extern "C" fn(*mut c_void);
/// `btCollisionObject::activate(bool forceActivation)`.
pub type ActivateFn = unsafe extern "C" fn(*mut CollisionObject, bool);
/// btDispatcher's `needsResponse(body0, body1)`, `getNumManifolds()`, `getManifoldByIndexInternal(index)` and
/// `getInternalManifoldPointer()`.
pub type NeedsResponseFn =
    unsafe extern "C" fn(*mut Dispatcher, *const CollisionObject, *const CollisionObject) -> bool;
pub type NumManifoldsFn = unsafe extern "C" fn(*mut Dispatcher) -> i32;
pub type ManifoldByIndexFn = unsafe extern "C" fn(*mut Dispatcher, i32) -> *mut PersistentManifold;
pub type ManifoldPointerFn = unsafe extern "C" fn(*mut Dispatcher) -> *mut *mut PersistentManifold;

/// The game's allocator pair, which grows an island's manifold array.
#[derive(Clone, Copy)]
pub struct Allocator {
    pub alloc: AlignedAllocFn,
    pub free: AlignedFreeFn,
}

/// The allocator returned null and the value was not appended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AllocFailed;

/// A manifold's two bodies.
///
/// # Safety
/// `manifold` points at a live manifold.
pub unsafe fn bodies(
    manifold: *const PersistentManifold,
) -> (*mut CollisionObject, *mut CollisionObject) {
    // SAFETY: the caller's contract; the fields are read by value.
    unsafe { ((*manifold).body0, (*manifold).body1) }
}

/// The number of points in a manifold.
///
/// # Safety
/// `manifold` points at a live manifold.
pub unsafe fn point_count(manifold: *const PersistentManifold) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { (*manifold).cached_points }
}

/// Whether the bodies overlap at any of the manifold's points: the test the game's trigger scan makes.
///
/// # Safety
/// `manifold` points at a live manifold.
pub unsafe fn touches(manifold: *const PersistentManifold) -> bool {
    // SAFETY: the caller's contract.
    let (points, count) = unsafe { (&(*manifold).points, (*manifold).cached_points) };
    points
        .iter()
        .take(usize::try_from(count).unwrap_or(0))
        .any(|point| point.distance < 0.0)
}

#[cfg(test)]
impl PersistentManifold {
    pub fn set_distances(&mut self, distances: &[f32]) {
        self.cached_points = distances.len() as i32;
        for (point, &distance) in self.points.iter_mut().zip(distances) {
            point.distance = distance;
        }
    }

    pub fn set_point_count(&mut self, points: i32) {
        self.cached_points = points;
    }
}

/// # Safety
/// `body` points at a live collision object.
pub unsafe fn flags(body: *const CollisionObject) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { (*body).flags }
}

/// # Safety
/// As for `flags`.
pub unsafe fn user_pointer(body: *const CollisionObject) -> *const c_void {
    // SAFETY: the caller's contract.
    unsafe { (*body).user_pointer }
}

#[cfg(test)]
impl CollisionObject {
    pub fn set_user_pointer(&mut self, user: *const c_void) {
        self.user_pointer = user;
    }
}

/// # Safety
/// As for `flags`.
pub unsafe fn island_tag(body: *const CollisionObject) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { (*body).island_tag }
}

/// # Safety
/// As for `flags`.
pub unsafe fn activation_state(body: *const CollisionObject) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { (*body).activation_state }
}

/// The two fields `activate` writes: the activation state and the deactivation time's bits.
///
/// # Safety
/// As for `flags`.
pub unsafe fn activation(body: *const CollisionObject) -> (i32, u32) {
    // SAFETY: the caller's contract.
    unsafe {
        (
            (*body).activation_state,
            (*body).deactivation_time.to_bits(),
        )
    }
}

/// Puts back what `activation` read.
///
/// # Safety
/// `body` points at a live collision object that nothing else touches meanwhile.
pub unsafe fn set_activation(body: *mut CollisionObject, (state, time): (i32, u32)) {
    // SAFETY: the caller's contract.
    unsafe {
        (*body).activation_state = state;
        (*body).deactivation_time = f32::from_bits(time);
    }
}

/// The address in the dispatcher's vtable slot `slot`.
///
/// # Safety
/// `dispatcher` points at a live polymorphic object whose vtable has that many slots.
pub unsafe fn dispatcher_slot(dispatcher: *const Dispatcher, slot: u32) -> usize {
    // SAFETY: the caller's contract.
    unsafe { *(*dispatcher).vtable.add(slot as usize) }
}

/// The island manager's active islands.
///
/// # Safety
/// `manager` points at a live island manager.
pub unsafe fn active_islands(manager: *const IslandManager) -> *const AlignedArray<*mut Island> {
    // SAFETY: the caller's contract; only the field's address is taken.
    unsafe { &raw const (*manager).active_islands }
}

/// An island's manifold array.
///
/// # Safety
/// `island` points at a live island.
pub unsafe fn manifolds_of(island: *mut Island) -> *mut AlignedArray<*mut PersistentManifold> {
    // SAFETY: the caller's contract; only the field's address is taken.
    unsafe { &raw mut (*island).manifolds }
}

/// An array's size and data, as read at one moment.
///
/// # Safety
/// `array` points at a live array.
pub unsafe fn array_parts<T>(array: *const AlignedArray<T>) -> (i32, *mut T) {
    // SAFETY: the caller's contract.
    unsafe { super::read_array(array) }
}

/// An array's elements, or an empty slice if it has no data.
///
/// # Safety
/// `array` points at a live array, and nothing writes it or its elements while the slice is used.
pub unsafe fn elements<'a, T>(array: *const AlignedArray<T>) -> &'a [T] {
    // SAFETY: the caller's contract.
    let (size, data) = unsafe { array_parts(array) };
    match usize::try_from(size) {
        // SAFETY: as above: `size` elements at `data`.
        Ok(size) if size > 0 && !data.is_null() => unsafe { slice::from_raw_parts(data, size) },
        _ => &[],
    }
}

/// Sets an array's size, leaving its storage as it is.
///
/// # Safety
/// `array` points at a live array whose capacity holds `size` elements, and nothing else touches it meanwhile.
pub unsafe fn set_size<T>(array: *mut AlignedArray<T>, size: i32) {
    // SAFETY: the caller's contract.
    unsafe { (*array).size = size };
}

/// `btAlignedObjectArray<T*>::push_back` as the game compiles it.
///
/// A full array grows to twice its size (or to one element) through the game's allocator, 16-byte aligned. The old
/// elements are copied over and the old block is freed if the array owned it.
///
/// # Safety
/// `array` points at a live array of pointers that nothing else touches meanwhile, and `allocator` is the game's
/// allocator that its storage came from.
pub unsafe fn push_back<T>(
    array: *mut AlignedArray<*mut T>,
    value: *mut T,
    allocator: Allocator,
) -> Result<(), AllocFailed> {
    // SAFETY: the caller's contract for every field access; the copy stays inside the old block's `size` elements
    // and the new block's `grown`.
    unsafe {
        let size = (*array).size;
        if size == (*array).capacity {
            let grown = if size != 0 { size * 2 } else { 1 };
            let bytes = grown as usize * size_of::<*mut T>();
            let block = (allocator.alloc)(bytes, 16).cast::<*mut T>();
            if block.is_null() {
                return Err(AllocFailed);
            }
            let old = (*array).data;
            if size > 0 {
                std::ptr::copy_nonoverlapping(old, block, size as usize);
            }
            if !old.is_null() && (*array).owns_memory {
                (allocator.free)(old.cast());
            }
            (*array).owns_memory = true;
            (*array).data = block;
            (*array).capacity = grown;
        }
        (*array).data.add(size as usize).write(value);
        (*array).size = size + 1;
    }
    Ok(())
}

#[cfg(test)]
pub mod test_objects;
#[cfg(test)]
mod tests;
