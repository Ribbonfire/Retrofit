//! Island bookkeeping in test memory, laid out as the game's: bodies, manifolds, active islands, an island manager and
//! a dispatcher. Also fakes of the game functions addManifoldsToIslands calls, and a model of the game's own loop
//! (Bullet 2.87's btSimulationIslandManagerMt::addManifoldsToIslands, matching the compiled one in the exe).
//!
//! Island arrays grow through the C runtime's aligned allocator, standing in for the game's own.

use std::cell::RefCell;
use std::mem;
use std::ptr;

use super::*;

unsafe extern "C" {
    fn _aligned_malloc(size: usize, alignment: usize) -> *mut c_void;
    fn _aligned_free(block: *mut c_void);
}

/// # Safety
/// As for `_aligned_malloc`.
pub unsafe extern "C" fn test_alloc(size: usize, alignment: i32) -> *mut c_void {
    // SAFETY: the caller's contract.
    unsafe { _aligned_malloc(size, alignment as usize) }
}

/// # Safety
/// `block` is null or came from `test_alloc` and is not used again.
pub unsafe extern "C" fn test_free(block: *mut c_void) {
    // SAFETY: the caller's contract.
    unsafe { _aligned_free(block) }
}

pub const ALLOCATOR: Allocator = Allocator {
    alloc: test_alloc,
    free: test_free,
};

/// Activation states and a collision flag that only the tests need.
pub const ACTIVE_TAG: i32 = 1;
pub const WANTS_DEACTIVATION: i32 = 3;
pub const DISABLE_DEACTIVATION: i32 = 4;
pub const STATIC_OBJECT: i32 = 1;

thread_local! {
    static ACTIVATED: RefCell<Vec<*mut CollisionObject>> = const { RefCell::new(Vec::new()) };
}

/// A body with these collision flags and every other field zero.
pub fn body_with_flags(flags: i32) -> CollisionObject {
    // SAFETY: every field is a byte array, an integer or a float.
    let mut body: CollisionObject = unsafe { mem::zeroed() };
    body.flags = flags;
    body
}

/// Bullet's activate. A body that is neither static nor kinematic (any body, if forced) has its deactivation time
/// reset and becomes active, unless deactivation or simulation is disabled for it. Every call is recorded.
///
/// # Safety
/// `body` points at a live collision object.
pub unsafe extern "C" fn test_activate(body: *mut CollisionObject, force: bool) {
    ACTIVATED.with_borrow_mut(|log| log.push(body));
    // SAFETY: the caller's contract.
    unsafe {
        if force || (*body).flags & (STATIC_OBJECT | KINEMATIC_OBJECT) == 0 {
            if !matches!((*body).activation_state, DISABLE_DEACTIVATION | 5) {
                (*body).activation_state = ACTIVE_TAG;
            }
            (*body).deactivation_time = 0.0;
        }
    }
}

/// The bodies `test_activate` was called on since the last call on this thread, in order.
pub fn take_activated() -> Vec<*mut CollisionObject> {
    ACTIVATED.take()
}

/// The game's getIsland over the manager's active islands. A test island keeps its id in its first four bytes.
///
/// # Safety
/// `manager` points at a live test manager.
pub unsafe extern "C" fn test_get_island(manager: *mut IslandManager, id: i32) -> *mut Island {
    // SAFETY: the caller's contract: live islands in a live array.
    unsafe {
        let (size, data) = array_parts(active_islands(manager));
        (0..size.max(0) as usize)
            .map(|k| *data.add(k))
            .find(|&island| island_id(island) == id)
            .unwrap_or(ptr::null_mut())
    }
}

// SAFETY (callers): `island` points at a live test island.
unsafe fn island_id(island: *const Island) -> i32 {
    // SAFETY: the caller's contract.
    unsafe {
        i32::from_le_bytes([
            (*island)._head[0],
            (*island)._head[1],
            (*island)._head[2],
            (*island)._head[3],
        ])
    }
}

/// The game's needsResponse (0x10ef9e0 in 1.1.0.915): true if both bodies respond to contacts and at least one is
/// neither static nor kinematic.
///
/// # Safety
/// Both bodies are live.
pub unsafe extern "C" fn test_needs_response(
    _dispatcher: *mut Dispatcher,
    body0: *const CollisionObject,
    body1: *const CollisionObject,
) -> bool {
    // SAFETY: the caller's contract.
    let (f0, f1) = unsafe { (flags(body0), flags(body1)) };
    f0 & NO_CONTACT_RESPONSE == 0 && f1 & NO_CONTACT_RESPONSE == 0 && (f0 & 3 == 0 || f1 & 3 == 0)
}

/// A dispatcher holding its manifold array the way ParallelDispatcher's getters read it.
#[repr(C)]
pub struct TestDispatcher {
    vtable: *const usize,
    count: i32,
    manifolds: *mut *mut PersistentManifold,
}

/// # Safety
/// `dispatcher` is a live TestDispatcher.
pub unsafe extern "C" fn test_num_manifolds(dispatcher: *mut Dispatcher) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { (*dispatcher.cast::<TestDispatcher>()).count }
}

/// # Safety
/// As for `test_num_manifolds`.
pub unsafe extern "C" fn test_manifold_pointer(
    dispatcher: *mut Dispatcher,
) -> *mut *mut PersistentManifold {
    // SAFETY: the caller's contract.
    let dispatcher = unsafe { &*dispatcher.cast::<TestDispatcher>() };
    if dispatcher.count == 0 {
        ptr::null_mut()
    } else {
        dispatcher.manifolds
    }
}

/// # Safety
/// As for `test_num_manifolds`, with `index` below its count.
pub unsafe extern "C" fn test_manifold_by_index(
    dispatcher: *mut Dispatcher,
    index: i32,
) -> *mut PersistentManifold {
    // SAFETY: the caller's contract.
    unsafe {
        *(*dispatcher.cast::<TestDispatcher>())
            .manifolds
            .add(index as usize)
    }
}

/// A body as a test world makes it.
#[derive(Clone, Copy, Debug)]
pub struct BodySpec {
    pub flags: i32,
    pub tag: i32,
    pub state: i32,
}

/// Bodies, manifolds between them, active islands, a manager and a dispatcher, all at fixed addresses.
pub struct World {
    bodies: Vec<CollisionObject>,
    /// Owns what `manifold_pointers` points at.
    _manifolds: Vec<PersistentManifold>,
    manifold_pointers: Vec<*mut PersistentManifold>,
    islands: Vec<Island>,
    island_pointers: Vec<*mut Island>,
    manager: Box<IslandManager>,
    vtable: Box<[usize; 11]>,
    dispatcher: Box<TestDispatcher>,
}

impl World {
    /// A world of `bodies`, one manifold per pair of body indices (None for a null body), and one empty active
    /// island per id in `island_ids`.
    pub fn new(
        bodies: &[BodySpec],
        pairs: &[(Option<usize>, Option<usize>)],
        island_ids: &[i32],
    ) -> Self {
        // Each vector is filled once and never grows, so its elements keep their addresses. Pointers into it all
        // derive from one `as_mut_ptr`, since the game's pointers are plain addresses too.
        let mut bodies: Vec<CollisionObject> = bodies
            .iter()
            .enumerate()
            .map(|(k, spec)| {
                // SAFETY: every field is a byte array, an integer or a float.
                let mut body: CollisionObject = unsafe { mem::zeroed() };
                body.flags = spec.flags;
                body.island_tag = spec.tag;
                body.activation_state = spec.state;
                body.deactivation_time = k as f32 * 0.25 + 0.5;
                body
            })
            .collect();
        let first_body = bodies.as_mut_ptr();
        let body_at =
            |index: Option<usize>| index.map_or(ptr::null_mut(), |k| first_body.wrapping_add(k));
        let mut manifolds: Vec<PersistentManifold> = pairs
            .iter()
            .map(|&(a, b)| {
                // SAFETY: every field is a byte array or a raw pointer.
                let mut manifold: PersistentManifold = unsafe { mem::zeroed() };
                manifold.body0 = body_at(a);
                manifold.body1 = body_at(b);
                manifold
            })
            .collect();
        let first_manifold = manifolds.as_mut_ptr();
        let manifold_pointers = (0..manifolds.len())
            .map(|k| first_manifold.wrapping_add(k))
            .collect();
        let mut islands: Vec<Island> = island_ids
            .iter()
            .map(|id| {
                // SAFETY: as above; an all-zero array is empty, owns nothing and has no storage.
                let mut island: Island = unsafe { mem::zeroed() };
                island._head[..4].copy_from_slice(&id.to_le_bytes());
                island
            })
            .collect();
        let first_island = islands.as_mut_ptr();
        let island_pointers = (0..islands.len())
            .map(|k| first_island.wrapping_add(k))
            .collect();
        let mut world = Self {
            bodies,
            _manifolds: manifolds,
            manifold_pointers,
            islands,
            island_pointers,
            // SAFETY: as above.
            manager: Box::new(unsafe { mem::zeroed() }),
            vtable: Box::new([0; 11]),
            dispatcher: Box::new(TestDispatcher {
                vtable: ptr::null(),
                count: 0,
                manifolds: ptr::null_mut(),
            }),
        };
        let needs: NeedsResponseFn = test_needs_response;
        let count: NumManifoldsFn = test_num_manifolds;
        let by_index: ManifoldByIndexFn = test_manifold_by_index;
        let array: ManifoldPointerFn = test_manifold_pointer;
        world.vtable[NEEDS_RESPONSE_SLOT as usize] = needs as usize;
        world.vtable[NUM_MANIFOLDS_SLOT as usize] = count as usize;
        world.vtable[MANIFOLD_BY_INDEX_SLOT as usize] = by_index as usize;
        world.vtable[MANIFOLD_POINTER_SLOT as usize] = array as usize;
        world.dispatcher.vtable = world.vtable.as_ptr();
        world.dispatcher.count =
            i32::try_from(world.manifold_pointers.len()).expect("test worlds are small");
        world.dispatcher.manifolds = world.manifold_pointers.as_mut_ptr();
        let islands = &mut world.manager.active_islands;
        islands.size = i32::try_from(world.island_pointers.len()).expect("test worlds are small");
        islands.capacity = islands.size;
        islands.data = world.island_pointers.as_mut_ptr();
        world
    }

    pub fn manager(&mut self) -> *mut IslandManager {
        &raw mut *self.manager
    }

    pub fn dispatcher(&mut self) -> *mut Dispatcher {
        (&raw mut *self.dispatcher).cast()
    }

    pub fn set_dispatcher_slot(&mut self, slot: u32, value: usize) {
        self.vtable[slot as usize] = value;
    }

    /// Each island's manifolds, as indices of the pairs the world was made with.
    pub fn island_contents(&self) -> Vec<Vec<usize>> {
        self.islands
            .iter()
            .map(|island| {
                let array = &island.manifolds;
                (0..array.size as usize)
                    // SAFETY: the array's own storage, `size` elements long.
                    .map(|k| unsafe { *array.data.add(k) })
                    .map(|manifold| {
                        self.manifold_pointers
                            .iter()
                            .position(|&known| known == manifold)
                            .expect("an island holds only the world's manifolds")
                    })
                    .collect()
            })
            .collect()
    }

    /// Each island's manifold array capacity, to check how it grew.
    pub fn island_capacities(&self) -> Vec<i32> {
        self.islands
            .iter()
            .map(|island| island.manifolds.capacity)
            .collect()
    }

    /// Each body's activation state and the bits of its deactivation time.
    pub fn activations(&self) -> Vec<(i32, u32)> {
        self.bodies
            .iter()
            .map(|body| (body.activation_state, body.deactivation_time.to_bits()))
            .collect()
    }

    /// Indices of the bodies in `activated`.
    pub fn body_indices(&self, activated: &[*mut CollisionObject]) -> Vec<usize> {
        activated
            .iter()
            .map(|&body| {
                self.bodies
                    .iter()
                    .position(|known| ptr::eq(known, body))
                    .expect("only the world's bodies are activated")
            })
            .collect()
    }

    /// Replaces the manifold pointer at `index` with null.
    pub fn null_manifold(&mut self, index: usize) {
        self.manifold_pointers[index] = ptr::null_mut();
    }

    /// Makes island `index` claim a full array of 2^30 manifolds with no storage, as a corrupt island might. Growing
    /// it on the next append overflows i32, which panics in a test build. Its contents must not be read.
    pub fn overfull_island(&mut self, index: usize) {
        let array = &mut self.islands[index].manifolds;
        array.size = 1 << 30;
        array.capacity = 1 << 30;
    }
}

impl Drop for World {
    fn drop(&mut self) {
        for island in &self.islands {
            let array = &island.manifolds;
            if array.owns_memory {
                // SAFETY: an owned block came from `test_alloc` through push_back.
                unsafe { test_free(array.data.cast()) };
            }
        }
    }
}

/// The game's loop run over the test fakes, as Bullet 2.87 writes it and the exe compiles it.
///
/// Manifolds are visited in index order and skipped when neither body is awake. An awake kinematic body that
/// responds to contacts wakes its partner. If needsResponse holds, the manifold goes to the island of body0's tag, or
/// of body1's when body0's is negative.
///
/// # Safety
/// The test world's manager and dispatcher, with no null body or manifold.
pub unsafe extern "C" fn model_add_manifolds(
    manager: *mut IslandManager,
    dispatcher: *mut Dispatcher,
) {
    // SAFETY: the caller's contract; the dispatcher's slots hold the test getters and needsResponse.
    unsafe {
        let count = mem::transmute::<usize, NumManifoldsFn>(dispatcher_slot(
            dispatcher,
            NUM_MANIFOLDS_SLOT,
        ))(dispatcher);
        let array = mem::transmute::<usize, ManifoldPointerFn>(dispatcher_slot(
            dispatcher,
            MANIFOLD_POINTER_SLOT,
        ))(dispatcher);
        let needs_response = mem::transmute::<usize, NeedsResponseFn>(dispatcher_slot(
            dispatcher,
            NEEDS_RESPONSE_SLOT,
        ));
        for i in 0..count.max(0) as usize {
            let manifold = *array.add(i);
            let (b0, b1) = bodies(manifold);
            let awake = |body: *mut CollisionObject| {
                !body.is_null() && activation_state(body) != ISLAND_SLEEPING
            };
            if !(awake(b0) || awake(b1)) {
                continue;
            }
            if flags(b0) & KINEMATIC_OBJECT != 0
                && activation_state(b0) != ISLAND_SLEEPING
                && flags(b0) & NO_CONTACT_RESPONSE == 0
            {
                test_activate(b1, false);
            }
            if flags(b1) & KINEMATIC_OBJECT != 0
                && activation_state(b1) != ISLAND_SLEEPING
                && flags(b1) & NO_CONTACT_RESPONSE == 0
            {
                test_activate(b0, false);
            }
            if needs_response(dispatcher, b0, b1) {
                let tag0 = island_tag(b0);
                let id = if tag0 >= 0 { tag0 } else { island_tag(b1) };
                let island = test_get_island(manager, id);
                if !island.is_null() {
                    push_back(manifolds_of(island), manifold, ALLOCATOR)
                        .expect("the C runtime allocates");
                }
            }
        }
    }
}
