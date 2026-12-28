//! Bullet's btPairCachingGhostObject, as area triggers use it: a no-response body with its own list of the bodies whose
//! boxes overlap its box, and a separate algorithm for each of them.
//!
//! The layout was read from the game's trigger scan, which goes through what each trigger holds. Its digest covers the
//! field offsets, the vtable slot and the size of a pair.

use std::ffi::c_void;
use std::mem::offset_of;
use std::slice;
use std::sync::atomic::{AtomicPtr, Ordering};

use super::AlignedArray;
use super::islands::{self, CollisionObject};

/// `btBroadphaseProxy`, up to its body.
#[repr(C)]
pub struct BroadphaseProxy {
    object: *const CollisionObject,
}

/// `btBroadphasePair`. The dispatcher's tasks write the algorithms of one list's pairs in parallel.
#[repr(C)]
pub struct BroadphasePair {
    proxies: [*const BroadphaseProxy; 2],
    algorithm: AtomicPtr<c_void>,
    _info: usize,
}

/// The game's proxy of an area trigger, up to the trigger's id.
#[repr(C)]
pub struct TriggerProxy {
    _head: [u8; 0x30],
    pub id: u32,
}

type PairsFn = unsafe extern "C-unwind" fn(*const PairList) -> *const AlignedArray<BroadphasePair>;

/// `btHashedOverlappingPairCache`'s vtable, up to getOverlappingPairArray.
#[repr(C)]
pub struct PairListVtable {
    _before: [usize; 6],
    pairs: PairsFn,
}

#[repr(C)]
pub struct PairList {
    vtable: *const PairListVtable,
}

/// `btPairCachingGhostObject`, up to its list.
#[repr(C)]
pub struct GhostObject {
    object: CollisionObject,
    _middle: [u8; 0x1a0 - size_of::<CollisionObject>()],
    list: *const PairList,
}

const _: () = {
    assert!(offset_of!(TriggerProxy, id) == 0x30);
    assert!(offset_of!(BroadphasePair, algorithm) == 0x10);
    assert!(size_of::<BroadphasePair>() == 0x20);
    assert!(offset_of!(PairListVtable, pairs) == 0x30);
    assert!(offset_of!(GhostObject, list) == 0x1a0);
};

/// Returns the algorithm that `ghost`'s own list has for `body`: `None` if the body is not in the list, and null if the
/// pair has not been computed yet.
///
/// # Safety
/// `ghost` is a live btPairCachingGhostObject, and no pair is added to or removed from its list during the call.
pub unsafe fn own_algorithm(
    ghost: *const GhostObject,
    body: *const CollisionObject,
) -> Option<*mut c_void> {
    // SAFETY: the caller's contract; the getter only returns the address of the list's array.
    let (size, data) = unsafe {
        let list = (*ghost).list;
        islands::array_parts(((*(*list).vtable).pairs)(list))
    };
    let size = usize::try_from(size).ok().filter(|_| !data.is_null())?;
    // SAFETY: the array holds `size` pairs. Other threads write only their algorithm field, which is atomic.
    let pairs = unsafe { slice::from_raw_parts(data.cast_const(), size) };
    pairs
        .iter()
        .find(|pair| {
            pair.proxies.iter().any(|&proxy| {
                // SAFETY: a pair's proxies live as long as the pair.
                unsafe { (*proxy).object == body }
            })
        })
        .map(|pair| pair.algorithm.load(Ordering::Relaxed))
}

#[cfg(test)]
pub mod test_ghosts {
    use std::ptr;

    use super::*;
    use crate::game::bullet::islands::NO_CONTACT_RESPONSE;
    use crate::game::bullet::islands::test_objects::body_with_flags;
    use crate::game::bullet::test_objects::array_to_read;

    #[repr(C)]
    struct TestList {
        head: PairList,
        array: AlignedArray<BroadphasePair>,
    }

    unsafe extern "C-unwind" fn pairs_of(
        list: *const PairList,
    ) -> *const AlignedArray<BroadphasePair> {
        // SAFETY: every test list is a `TestList`, which starts with a `PairList`.
        unsafe { &raw const (*list.cast::<TestList>()).array }
    }

    static VTABLE: PairListVtable = PairListVtable {
        _before: [0; 6],
        pairs: pairs_of,
    };

    /// A trigger in test memory with a list of bodies and their algorithms.
    pub struct TestGhost {
        ghost: Box<GhostObject>,
        _list: Box<TestList>,
        _pairs: Vec<BroadphasePair>,
        _proxies: Vec<BroadphaseProxy>,
    }

    impl TestGhost {
        pub fn holding(bodies: &[(&CollisionObject, *mut c_void)], proxy: *const c_void) -> Self {
            let mut object = body_with_flags(NO_CONTACT_RESPONSE);
            object.set_user_pointer(proxy);
            let mut ghost = Box::new(GhostObject {
                object,
                _middle: [0; _],
                list: ptr::null(),
            });
            let proxies: Vec<BroadphaseProxy> = [ptr::from_ref(&*ghost).cast()]
                .into_iter()
                .chain(bodies.iter().map(|&(body, _)| ptr::from_ref(body)))
                .map(|object| BroadphaseProxy { object })
                .collect();
            let mut pairs = Vec::new();
            for (index, &(_, algorithm)) in bodies.iter().enumerate() {
                let mut sides = [&raw const proxies[0], &raw const proxies[index + 1]];
                // The game orders a pair's proxies by id, so the ghost can be on either side.
                if index % 2 == 1 {
                    sides.reverse();
                }
                pairs.push(BroadphasePair {
                    proxies: sides,
                    algorithm: AtomicPtr::new(algorithm),
                    _info: 0,
                });
            }
            let list = Box::new(TestList {
                head: PairList { vtable: &VTABLE },
                array: array_to_read(&pairs),
            });
            ghost.list = ptr::from_ref(&*list).cast();
            Self {
                ghost,
                _list: list,
                _pairs: pairs,
                _proxies: proxies,
            }
        }

        pub fn object(&self) -> &CollisionObject {
            &self.ghost.object
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ptr;

    use super::test_ghosts::TestGhost;
    use super::*;
    use crate::game::bullet::islands::test_objects::body_with_flags;

    #[test]
    fn a_ghost_s_list_gives_each_body_s_algorithm_whichever_side_it_is_on() {
        let bodies = [0; 4].map(body_with_flags);
        let algorithms = [0x100, 0x200, 0].map(ptr::without_provenance_mut::<c_void>);
        let ghost = TestGhost::holding(
            &[
                (&bodies[0], algorithms[0]),
                (&bodies[1], algorithms[1]),
                (&bodies[2], algorithms[2]),
            ],
            ptr::null(),
        );
        let own = |body: &CollisionObject| {
            // SAFETY: the test ghost and its list live on this frame.
            unsafe { own_algorithm(ptr::from_ref(ghost.object()).cast(), body) }
        };
        assert_eq!(own(&bodies[0]), Some(algorithms[0]));
        assert_eq!(own(&bodies[1]), Some(algorithms[1]));
        assert_eq!(own(&bodies[2]), Some(ptr::null_mut()));
        assert_eq!(own(&bodies[3]), None);
        let empty = TestGhost::holding(&[], ptr::null());
        // SAFETY: as above.
        let none = unsafe { own_algorithm(ptr::from_ref(empty.object()).cast(), &bodies[0]) };
        assert_eq!(none, None);
    }
}
