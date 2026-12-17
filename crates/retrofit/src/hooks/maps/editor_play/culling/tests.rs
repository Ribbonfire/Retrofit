use super::Culling;
use crate::game::build::editor_play::culling::{JOB, NODES};

const ID: u32 = 0x0300_0017;

/// A culling component with its job at `JOB` and the job's node list at `NODES`, in leaked memory like the game's.
fn component(nodes: usize) -> (*mut u8, *mut usize) {
    let job = Box::leak(vec![0usize; NODES / 8 + 1].into_boxed_slice());
    job[NODES / 8] = nodes;
    let component = Box::leak(vec![0usize; JOB / 8 + 1].into_boxed_slice());
    component[JOB / 8] = job.as_mut_ptr() as usize;
    (component.as_mut_ptr().cast(), job[NODES / 8..].as_mut_ptr())
}

thread_local! {
    static FOUND: std::cell::Cell<(usize, u32, usize)> = const { std::cell::Cell::new((0, 0, 0)) };
}

/// The registry's lookup: returns this thread's component when called with the expected registry and id.
unsafe extern "C-unwind" fn lookup(registry: *mut u8, id: u32) -> *mut u8 {
    let (expected, expected_id, component) = FOUND.with(std::cell::Cell::get);
    if registry as usize == expected && id == expected_id {
        component as *mut u8
    } else {
        std::ptr::null_mut()
    }
}

fn culling(registry: &'static *mut u8, component: *mut u8) -> Culling {
    let id: &'static u32 = Box::leak(Box::new(ID));
    FOUND.with(|found| found.set((*registry as usize, ID, component as usize)));
    Culling {
        registry,
        id,
        lookup,
    }
}

fn registry() -> &'static *mut u8 {
    let registry = Box::leak(Box::new(0u64));
    Box::leak(Box::new(std::ptr::from_mut(registry).cast()))
}

#[test]
fn letting_go_sets_the_jobs_node_list_to_none() {
    let (component, nodes) = component(0x1c4_f57c_0d00);
    // SAFETY: the test's own memory and lookup.
    assert!(unsafe { culling(registry(), component).let_go() });
    // SAFETY: as above.
    assert_eq!(unsafe { nodes.read() }, 0);
    // Again, now that no list is held.
    // SAFETY: as above.
    assert!(!unsafe { culling(registry(), component).let_go() });
}

#[test]
fn no_registry_component_or_job_is_left_alone() {
    let (component, nodes) = component(0x1c4_f57c_0d00);
    let none: &'static *mut u8 = Box::leak(Box::new(std::ptr::null_mut()));
    // SAFETY: the test's own memory and lookup.
    assert!(!unsafe { culling(none, component).let_go() });
    // SAFETY: as above.
    assert!(!unsafe { culling(registry(), std::ptr::null_mut()).let_go() });
    // SAFETY: as above.
    assert_eq!(unsafe { nodes.read() }, 0x1c4_f57c_0d00);
    let jobless = Box::leak(vec![0usize; JOB / 8 + 1].into_boxed_slice());
    // SAFETY: as above.
    assert!(!unsafe { culling(registry(), jobless.as_mut_ptr().cast()).let_go() });
}
