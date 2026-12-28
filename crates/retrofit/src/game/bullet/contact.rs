//! Bullet's contact-added callback as Scrap Mechanic's exe calls it.
//!
//! btManifoldResult::addContactPoint stores a new point in its manifold. If either object's collision flags have
//! CF_CUSTOM_MATERIAL_CALLBACK, it then calls the global `gContactAddedCallback` with the stored point and both
//! objects' wrappers and ignores the return value. The game's callback is its material lookup (0xcc8a40 in
//! 1.1.0.915): it writes the point's combined friction and restitution, and for a triangle shape also its normal and
//! positions.

use std::ffi::c_void;
use std::mem::offset_of;

use super::islands::{self, CollisionObject, NO_CONTACT_RESPONSE};
use crate::game::buoyancy::Matrix;

/// `btManifoldPoint`'s size: the stride of a manifold's point array.
pub const POINT_SIZE: usize = 0xd0;
/// The point's `m_combinedFriction` and `m_combinedRestitution`, the two f32 the lookup writes for every point.
pub const COMBINED_FRICTION: usize = 0x54;
pub const COMBINED_RESTITUTION: usize = 0x60;

/// `btCollisionObjectWrapper`, up to its transform. A compound's algorithms wrap each child with the compound's wrapper
/// as parent; a body the dispatcher pairs directly has no parent.
#[repr(C)]
pub struct ObjectWrapper {
    parent: *const ObjectWrapper,
    shape: *const c_void,
    object: *const CollisionObject,
    place: *const Matrix,
}

const _: () = assert!(offset_of!(ObjectWrapper, shape) == 0x08);
const _: () = assert!(offset_of!(ObjectWrapper, object) == 0x10);
const _: () = assert!(offset_of!(ObjectWrapper, place) == 0x18);

/// `ContactAddedCallback`: the stored point, then each object's wrapper, part id and index.
pub type ContactAddedFn = unsafe extern "C-unwind" fn(
    point: *mut u8,
    wrapper0: *const ObjectWrapper,
    part0: i32,
    index0: i32,
    wrapper1: *const ObjectWrapper,
    part1: i32,
    index1: i32,
) -> bool;

/// Whether either object is a no-response one (an area trigger, water included, or a character). Such a pair's
/// points never reach a solver.
///
/// # Safety
/// Both wrappers point at live wrappers of live objects, as the callback's arguments do.
pub unsafe fn either_no_response(
    wrapper0: *const ObjectWrapper,
    wrapper1: *const ObjectWrapper,
) -> bool {
    // SAFETY: the caller's contract.
    unsafe { no_response(wrapper0) || no_response(wrapper1) }
}

/// Whether the wrapper's object is a no-response one.
///
/// # Safety
/// The wrapper points at a live wrapper of a live object.
pub unsafe fn no_response(wrapper: *const ObjectWrapper) -> bool {
    // SAFETY: the caller's contract.
    unsafe { islands::flags((*wrapper).object) & NO_CONTACT_RESPONSE != 0 }
}

/// Whether the wrapper's object belongs to a physics proxy whose vtable is `vtable`.
///
/// The game sets each collision object's user pointer to a proxy of its kind. Its contact-processed callback
/// (0xe051c0 in 1.1.0.915) tells the kinds apart by slot 0 of the proxy's vtable, the physics type: 4 for a creation's
/// body, 7 for a character, 11 for every area trigger, water included. Comparing against one class's own vtable
/// therefore excludes the other area triggers too.
///
/// # Safety
/// The wrapper points at a live wrapper of a live object, whose user pointer is null or the object's live proxy.
pub unsafe fn proxy_has_vtable(wrapper: *const ObjectWrapper, vtable: usize) -> bool {
    // SAFETY: the caller's contract.
    let proxy = unsafe { islands::user_pointer((*wrapper).object) }.cast::<usize>();
    // SAFETY: a proxy is a C++ object, its vtable pointer its first field (the caller's contract).
    !proxy.is_null() && unsafe { *proxy } == vtable
}

/// Whether the wrapper is for a child of a compound, i.e. has the compound's wrapper as parent.
///
/// # Safety
/// The wrapper points at a live wrapper.
pub unsafe fn has_parent(wrapper: *const ObjectWrapper) -> bool {
    // SAFETY: the caller's contract.
    unsafe { !(*wrapper).parent.is_null() }
}

/// The wrapper's shape: the whole body's, or one child's.
///
/// # Safety
/// The wrapper points at a live wrapper.
pub unsafe fn shape(wrapper: *const ObjectWrapper) -> *const c_void {
    // SAFETY: the caller's contract.
    unsafe { (*wrapper).shape }
}

/// The wrapper's body.
///
/// # Safety
/// The wrapper points at a live wrapper.
pub unsafe fn object(wrapper: *const ObjectWrapper) -> *const CollisionObject {
    // SAFETY: the caller's contract.
    unsafe { (*wrapper).object }
}

/// The transform of the wrapper's shape in the world: three basis rows, then the origin. A row's product with a point
/// in the shape, plus the origin, gives one world coordinate.
///
/// # Safety
/// The wrapper points at a live wrapper, and nothing moves its body while the reference is used.
pub unsafe fn place<'a>(wrapper: *const ObjectWrapper) -> &'a Matrix {
    // SAFETY: the caller's contract; a wrapper always has a transform.
    unsafe { &*(*wrapper).place }
}

/// Whether two copies of one point differ outside its combined friction and restitution.
pub fn differs_beyond_material(before: &[u8; POINT_SIZE], after: &[u8; POINT_SIZE]) -> bool {
    let material = [
        COMBINED_FRICTION..COMBINED_FRICTION + 4,
        COMBINED_RESTITUTION..COMBINED_RESTITUTION + 4,
    ];
    before
        .iter()
        .zip(after)
        .enumerate()
        .any(|(at, (b, a))| b != a && !material.iter().any(|field| field.contains(&at)))
}

#[cfg(test)]
impl ObjectWrapper {
    pub fn over(object: &CollisionObject) -> Self {
        Self {
            parent: std::ptr::null(),
            shape: std::ptr::null(),
            object,
            place: std::ptr::null(),
        }
    }

    pub fn at(self, place: &Matrix) -> Self {
        Self { place, ..self }
    }

    pub fn with_shape(self, shape: *const c_void) -> Self {
        Self { shape, ..self }
    }

    /// The wrapper of a compound's part, `parent` the compound's wrapper.
    pub fn part_of(object: &CollisionObject, parent: &ObjectWrapper) -> Self {
        Self {
            parent,
            ..Self::over(object)
        }
    }
}

#[cfg(test)]
pub mod test_proxies {
    use std::ffi::c_void;
    use std::ptr;

    /// Vtable addresses for test proxies: only compared, never called.
    pub const WATER_VTABLE: usize = 0x7172_d368;
    pub const CHARACTER_VTABLE: usize = 0x7174_c310;

    /// A physics proxy in test memory. The vtable pointer gives its class, and the rest leaves room for a trigger's id.
    #[repr(C)]
    pub struct TestProxy {
        vtable: usize,
        _rest: [usize; 6],
    }

    impl TestProxy {
        pub fn with_vtable(vtable: usize) -> Self {
            Self {
                vtable,
                _rest: [0; 6],
            }
        }

        pub fn pointer(&self) -> *const c_void {
            ptr::from_ref(self).cast()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_proxies::{CHARACTER_VTABLE, TestProxy, WATER_VTABLE};
    use super::*;
    use crate::game::bullet::islands::KINEMATIC_OBJECT;
    use crate::game::bullet::islands::test_objects::body_with_flags;

    #[test]
    fn only_a_proxy_of_the_class_asked_for_matches_its_vtable() {
        let water = TestProxy::with_vtable(WATER_VTABLE);
        let character = TestProxy::with_vtable(CHARACTER_VTABLE);
        let object_of = |proxy: Option<&TestProxy>| {
            let mut object = body_with_flags(NO_CONTACT_RESPONSE);
            object.set_user_pointer(proxy.map_or(std::ptr::null(), TestProxy::pointer));
            object
        };
        let matches = |object: &CollisionObject| {
            let wrapper = ObjectWrapper::over(object);
            // SAFETY: the wrapper, its object and the object's proxy live on this frame.
            unsafe { proxy_has_vtable(&wrapper, WATER_VTABLE) }
        };
        assert!(matches(&object_of(Some(&water))));
        assert!(!matches(&object_of(Some(&character))));
        assert!(!matches(&object_of(None)));
    }

    #[test]
    fn a_pair_is_no_response_when_either_object_says_so() {
        let solid = body_with_flags(0);
        let kinematic = body_with_flags(KINEMATIC_OBJECT);
        let trigger = body_with_flags(NO_CONTACT_RESPONSE);
        let trigger_kinematic = body_with_flags(NO_CONTACT_RESPONSE | KINEMATIC_OBJECT);
        let either = |a: &CollisionObject, b: &CollisionObject| {
            let (a, b) = (ObjectWrapper::over(a), ObjectWrapper::over(b));
            // SAFETY: both wrappers and their objects live on this frame.
            unsafe { either_no_response(&a, &b) }
        };
        assert!(!either(&solid, &solid));
        assert!(!either(&solid, &kinematic));
        assert!(either(&trigger, &solid));
        assert!(either(&solid, &trigger));
        assert!(either(&trigger, &trigger));
        assert!(either(&kinematic, &trigger_kinematic));
    }

    #[test]
    fn one_wrapper_tells_its_own_response_and_whether_it_is_a_part() {
        let solid = body_with_flags(KINEMATIC_OBJECT);
        let trigger = body_with_flags(NO_CONTACT_RESPONSE | KINEMATIC_OBJECT);
        let creation = ObjectWrapper::over(&solid);
        let part = ObjectWrapper::part_of(&solid, &creation);
        let water = ObjectWrapper::over(&trigger);
        // SAFETY: the wrappers and their objects live on this frame.
        unsafe {
            assert!(!no_response(&part));
            assert!(no_response(&water));
            assert!(has_parent(&part));
            assert!(!has_parent(&creation));
            assert!(!has_parent(&water));
        }
    }

    #[test]
    fn only_bytes_outside_friction_and_restitution_count_as_a_difference() {
        let before = [0u8; POINT_SIZE];
        let mut after = before;
        after[COMBINED_FRICTION] = 1;
        after[COMBINED_FRICTION + 3] = 2;
        after[COMBINED_RESTITUTION + 2] = 3;
        assert!(!differs_beyond_material(&before, &after));
        for at in [
            0,
            COMBINED_FRICTION - 1,
            COMBINED_FRICTION + 4,
            COMBINED_RESTITUTION - 1,
            COMBINED_RESTITUTION + 4,
            POINT_SIZE - 1,
        ] {
            let mut changed = after;
            changed[at] ^= 0x80;
            assert!(differs_beyond_material(&before, &changed), "byte {at:#x}");
        }
    }
}
