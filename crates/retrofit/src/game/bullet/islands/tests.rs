use std::cell::Cell;
use std::ptr;

use super::test_objects::{test_alloc, test_free};
use super::*;

thread_local! {
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
    static FREES: Cell<usize> = const { Cell::new(0) };
}

unsafe extern "C" fn counting_alloc(size: usize, alignment: i32) -> *mut c_void {
    ALLOCS.set(ALLOCS.get() + 1);
    // SAFETY: the caller's contract, passed on.
    unsafe { test_alloc(size, alignment) }
}

unsafe extern "C" fn counting_free(block: *mut c_void) {
    FREES.set(FREES.get() + 1);
    // SAFETY: as above.
    unsafe { test_free(block) }
}

unsafe extern "C" fn failing_alloc(_size: usize, _alignment: i32) -> *mut c_void {
    ptr::null_mut()
}

const COUNTING: Allocator = Allocator {
    alloc: counting_alloc,
    free: counting_free,
};

fn counts() -> (usize, usize) {
    (ALLOCS.get(), FREES.get())
}

fn empty() -> AlignedArray<*mut u32> {
    AlignedArray {
        _allocator: 1,
        size: 0,
        capacity: 0,
        data: ptr::null_mut(),
        owns_memory: true,
    }
}

fn contents(array: &AlignedArray<*mut u32>) -> Vec<*mut u32> {
    // SAFETY: the array's own storage, `size` elements long.
    (0..array.size as usize)
        .map(|k| unsafe { *array.data.add(k) })
        .collect()
}

fn release(array: &mut AlignedArray<*mut u32>) {
    if array.owns_memory {
        // SAFETY: an owned block came from test_alloc through push_back.
        unsafe { test_free(array.data.cast()) };
    }
}

fn value(k: usize) -> *mut u32 {
    ptr::without_provenance_mut(0x1000 + k * 8)
}

#[test]
fn push_back_grows_an_empty_array_to_one_slot_then_doubles() {
    let mut array = empty();
    let mut capacities = Vec::new();
    for k in 0..5 {
        // SAFETY: a live array owned by this test, its storage from the counting allocator.
        unsafe { push_back(&raw mut array, value(k), COUNTING) }.unwrap();
        capacities.push(array.capacity);
    }
    assert_eq!(capacities, [1, 2, 4, 4, 8]);
    assert_eq!(contents(&array), (0..5).map(value).collect::<Vec<_>>());
    assert!(array.owns_memory);
    assert_eq!(
        array.data as usize % 16,
        0,
        "the game's arrays are 16-byte aligned"
    );
    // Four growths, each freeing the block before it except the first (there was none).
    assert_eq!(counts(), (4, 3));
    release(&mut array);
}

#[test]
fn push_back_into_spare_capacity_allocates_nothing() {
    let mut array = empty();
    // SAFETY: as above.
    unsafe {
        push_back(&raw mut array, value(0), COUNTING).unwrap();
        push_back(&raw mut array, value(1), COUNTING).unwrap();
        push_back(&raw mut array, value(2), COUNTING).unwrap();
    }
    let before = counts();
    // SAFETY: as above; capacity 4 holds a fourth.
    unsafe { push_back(&raw mut array, value(3), COUNTING) }.unwrap();
    assert_eq!(counts(), before);
    assert_eq!(array.size, 4);
    release(&mut array);
}

#[test]
fn push_back_leaves_borrowed_storage_to_its_owner() {
    let mut borrowed = vec![value(0), value(1)];
    let mut array = AlignedArray {
        _allocator: 1,
        size: 2,
        capacity: 2,
        data: borrowed.as_mut_ptr(),
        owns_memory: false,
    };
    // SAFETY: the array's storage is `borrowed`, which outlives it; push_back must not free it.
    unsafe { push_back(&raw mut array, value(2), COUNTING) }.unwrap();
    assert_eq!(counts(), (1, 0));
    assert!(array.owns_memory);
    assert_ne!(array.data, borrowed.as_mut_ptr());
    assert_eq!(contents(&array), [value(0), value(1), value(2)]);
    assert_eq!(borrowed, [value(0), value(1)]);
    release(&mut array);
}

#[test]
fn a_failed_allocation_appends_nothing() {
    let mut storage = vec![value(0)];
    let mut array = AlignedArray {
        _allocator: 1,
        size: 1,
        capacity: 1,
        data: storage.as_mut_ptr(),
        owns_memory: false,
    };
    let failing = Allocator {
        alloc: failing_alloc,
        free: counting_free,
    };
    // SAFETY: as above.
    let result = unsafe { push_back(&raw mut array, value(1), failing) };
    assert_eq!(result, Err(AllocFailed));
    assert_eq!(
        (array.size, array.capacity, array.data, array.owns_memory),
        (1, 1, storage.as_mut_ptr(), false)
    );
    assert_eq!(FREES.get(), 0);
}

#[test]
fn the_model_files_each_manifold_by_the_game_rules() {
    use super::test_objects::{BodySpec, World, model_add_manifolds, take_activated};
    let awake = |tag| BodySpec {
        flags: 0,
        tag,
        state: 1,
    };
    let asleep = |tag| BodySpec {
        flags: 0,
        tag,
        state: ISLAND_SLEEPING,
    };
    let kinematic = BodySpec {
        flags: KINEMATIC_OBJECT,
        tag: -1,
        state: 1,
    };
    let ghost = BodySpec {
        flags: NO_CONTACT_RESPONSE,
        tag: 7,
        state: 1,
    };
    let bodies = [
        awake(7),
        asleep(7),
        asleep(9),
        asleep(9),
        kinematic,
        asleep(-1),
        ghost,
        awake(11),
    ];
    let pairs = [
        (Some(0), Some(1)), // awake + asleep: island 7
        (Some(2), Some(3)), // both asleep: skipped
        (Some(4), Some(2)), // kinematic wakes body 2; body0's tag is negative: island 9
        (Some(5), Some(6)), // the ghost responds to nothing: no island
        (Some(7), Some(1)), // island 11 is not active: dropped
    ];
    let mut world = World::new(&bodies, &pairs, &[7, 9]);
    take_activated();
    // SAFETY: the world's own manager and dispatcher, no null body or manifold.
    unsafe { model_add_manifolds(world.manager(), world.dispatcher()) };
    assert_eq!(world.island_contents(), [vec![0], vec![2]]);
    assert_eq!(world.body_indices(&take_activated()), [2]);
    assert_eq!(
        world.activations()[2].0,
        1,
        "the kinematic body's partner woke"
    );
}
