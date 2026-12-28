//! Bullet's convex-convex collision algorithm as Scrap Mechanic's exe lays it out.
//!
//! Its vtable has processCollision in slot 1 and getAllContactManifolds in slot 3.
//! The algorithm keeps its manifold at +0x60 and an "own manifold" flag at +0x58. getAllContactManifolds reads both
//! (`cmp qword [rcx+0x60], 0`, then `cmp byte [rcx+0x58], 0`) and processCollision reads the manifold's point count
//! at +0x360, so the digests discovery checks for those two functions pin all three offsets.

use std::ffi::c_void;
use std::mem::offset_of;

use super::contact::ObjectWrapper;
use super::islands::{self, PersistentManifold};

/// Vtable slots of processCollision and getAllContactManifolds. The second is only used by discovery's routes,
/// which are built in tests.
pub const PROCESS_SLOT: u32 = 1;
#[cfg(test)]
pub const MANIFOLDS_SLOT: u32 = 3;

/// `btConvexConvexAlgorithm`, up to its manifold.
#[repr(C)]
pub struct ConvexAlgorithm {
    vtable: usize,
    _head: [u8; 0x50],
    /// `m_ownManifold`: the algorithm created the manifold and is its only writer. A manifold passed in by a triangle
    /// mesh's algorithm is shared by all of its triangles and is not owned.
    own_manifold: u8,
    manifold: *mut PersistentManifold,
}

const _: () = {
    assert!(offset_of!(ConvexAlgorithm, own_manifold) == 0x58);
    assert!(offset_of!(ConvexAlgorithm, manifold) == 0x60);
};

/// `processCollision(body0Wrap, body1Wrap, dispatchInfo, resultOut)`, with `this` first.
pub type ProcessFn = unsafe extern "C-unwind" fn(
    algorithm: *mut ConvexAlgorithm,
    wrapper0: *const ObjectWrapper,
    wrapper1: *const ObjectWrapper,
    info: *const c_void,
    result: *mut c_void,
);

/// The vtable of a collision algorithm of any class.
///
/// # Safety
/// `algorithm` points at a live collision algorithm.
pub unsafe fn vtable_of(algorithm: *const ConvexAlgorithm) -> usize {
    // SAFETY: a C++ object's vtable pointer is its first field, whatever its class.
    unsafe { (*algorithm).vtable }
}

/// The number of points in the algorithm's own manifold, or 0 if it has none or fills a shared one.
///
/// # Safety
/// `algorithm` points at a live convex-convex algorithm, whose manifold, when it has one, is live.
pub unsafe fn own_points(algorithm: *const ConvexAlgorithm) -> i32 {
    // SAFETY: the caller's contract; the fields are read by value.
    let (own, manifold) = unsafe { ((*algorithm).own_manifold, (*algorithm).manifold) };
    if own == 0 || manifold.is_null() {
        return 0;
    }
    // SAFETY: the algorithm's own manifold, live (the caller's contract).
    unsafe { islands::point_count(manifold) }
}

/// Whether any point of the algorithm's own manifold has a distance below 0, i.e. its two shapes overlap there.
///
/// # Safety
/// As for `own_points`.
pub unsafe fn own_touches(algorithm: *const ConvexAlgorithm) -> bool {
    // SAFETY: the caller's contract; an algorithm that counts own points has a live manifold.
    unsafe { own_points(algorithm) > 0 && islands::touches((*algorithm).manifold) }
}

#[cfg(test)]
pub mod test_algorithms {
    use std::{mem, ptr};

    use super::*;

    /// A zeroed convex-convex algorithm and manifold in test memory. Both are reached only through raw pointers, as
    /// in the game, so a fake narrowphase may write through the algorithm while the test still holds this.
    pub struct TestAlgorithm {
        algorithm: *mut ConvexAlgorithm,
        manifold: *mut PersistentManifold,
    }

    impl TestAlgorithm {
        /// No manifold yet, like a new pair's algorithm.
        pub fn new() -> Self {
            Self {
                // SAFETY: every field is a byte array, an integer or a raw pointer.
                algorithm: Box::into_raw(Box::new(unsafe { mem::zeroed() })),
                // SAFETY: as above.
                manifold: Box::into_raw(Box::new(unsafe { mem::zeroed() })),
            }
        }

        /// An algorithm with a manifold of `points` points, owned or shared.
        pub fn with_manifold(own: bool, points: i32) -> Self {
            let mut made = Self::new();
            // SAFETY: the algorithm this owns.
            unsafe {
                (*made.algorithm).own_manifold = u8::from(own);
                (*made.algorithm).manifold = made.manifold;
            }
            made.set_points(points);
            made
        }

        pub fn of_class(self, vtable: usize) -> Self {
            // SAFETY: the algorithm this owns.
            unsafe { (*self.algorithm).vtable = vtable };
            self
        }

        pub fn set_points(&mut self, points: i32) {
            // SAFETY: the manifold this owns.
            unsafe { (*self.manifold).set_point_count(points) };
        }

        pub fn set_distances(&mut self, distances: &[f32]) {
            // SAFETY: the manifold this owns.
            unsafe { (*self.manifold).set_distances(distances) };
        }

        pub fn points(&self) -> i32 {
            // SAFETY: as above.
            unsafe { islands::point_count(self.manifold) }
        }

        pub fn pointer(&self) -> *mut ConvexAlgorithm {
            self.algorithm
        }

        /// Detaches the manifold from the algorithm.
        pub fn without_manifold(self) -> Self {
            // SAFETY: the algorithm this owns.
            unsafe { (*self.algorithm).manifold = ptr::null_mut() };
            self
        }
    }

    impl Drop for TestAlgorithm {
        fn drop(&mut self) {
            // SAFETY: both came from Box::into_raw in `new` and are freed only here.
            unsafe {
                drop(Box::from_raw(self.algorithm));
                drop(Box::from_raw(self.manifold));
            }
        }
    }

    /// The manifold the algorithm fills, owned or shared, or null.
    ///
    /// # Safety
    /// `algorithm` points at a live test algorithm.
    pub unsafe fn manifold_of(algorithm: *const ConvexAlgorithm) -> *mut PersistentManifold {
        // SAFETY: the caller's contract.
        unsafe { (*algorithm).manifold }
    }
}

#[cfg(test)]
mod tests {
    use super::test_algorithms::TestAlgorithm;
    use super::*;

    fn own_points_of(algorithm: &TestAlgorithm) -> i32 {
        // SAFETY: the test's live algorithm and manifold.
        unsafe { own_points(algorithm.pointer()) }
    }

    #[test]
    fn only_a_manifold_the_algorithm_owns_counts_its_points() {
        assert_eq!(own_points_of(&TestAlgorithm::new()), 0);
        assert_eq!(own_points_of(&TestAlgorithm::with_manifold(true, 0)), 0);
        assert_eq!(own_points_of(&TestAlgorithm::with_manifold(true, 3)), 3);
        assert_eq!(own_points_of(&TestAlgorithm::with_manifold(false, 3)), 0);
        assert_eq!(
            own_points_of(&TestAlgorithm::with_manifold(true, 3).without_manifold()),
            0
        );
    }
}
