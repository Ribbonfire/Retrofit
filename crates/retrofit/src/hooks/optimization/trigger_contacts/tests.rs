use std::cell::Cell;
use std::ffi::c_void;
use std::ptr;
use std::thread;

use super::*;
use crate::game::bullet::contact::COMBINED_FRICTION;
use crate::game::bullet::islands::test_objects::body_with_flags;
use crate::game::bullet::islands::{CollisionObject, NO_CONTACT_RESPONSE};

/// `btManifoldPoint::m_normalWorldOnB`, a field the lookup writes only for a triangle's point.
const NORMAL: usize = 0x40;

#[derive(Clone, Copy)]
enum Writes {
    Friction,
    Normal,
}

/// The arguments the fake lookup saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seen {
    point: *mut u8,
    wrappers: [*const ObjectWrapper; 2],
    parts: [i32; 2],
    indices: [i32; 2],
}

thread_local! {
    static WRITES: Cell<Writes> = const { Cell::new(Writes::Friction) };
    static SEEN: Cell<Vec<Seen>> = const { Cell::new(Vec::new()) };
}

// The game's lookup as the tests see it: it records its arguments, writes one byte of the point and returns true.
unsafe extern "C-unwind" fn fake_lookup(
    point: *mut u8,
    wrapper0: *const ObjectWrapper,
    part0: i32,
    index0: i32,
    wrapper1: *const ObjectWrapper,
    part1: i32,
    index1: i32,
) -> bool {
    let mut seen = SEEN.take();
    seen.push(Seen {
        point,
        wrappers: [wrapper0, wrapper1],
        parts: [part0, part1],
        indices: [index0, index1],
    });
    SEEN.set(seen);
    let at = match WRITES.get() {
        Writes::Friction => COMBINED_FRICTION,
        Writes::Normal => NORMAL,
    };
    // SAFETY: the test's point, POINT_SIZE bytes.
    unsafe { *point.add(at) ^= 0x3f };
    true
}

fn seen() -> Vec<Seen> {
    SEEN.take()
}

struct Bodies {
    solid: CollisionObject,
    trigger: CollisionObject,
}

impl Bodies {
    fn new() -> Self {
        Self {
            solid: body_with_flags(0),
            trigger: body_with_flags(NO_CONTACT_RESPONSE),
        }
    }
}

fn contact(point: &mut [u8; POINT_SIZE], a: &ObjectWrapper, b: &ObjectWrapper) -> Contact {
    Contact {
        point: point.as_mut_ptr(),
        wrappers: [ptr::from_ref(a), ptr::from_ref(b)],
        parts: [3, -1],
        indices: [7, 11],
    }
}

fn lever(mode: LeverMode, counters: &TriggerContactCounters, flush_every: u32) -> Lever<'_> {
    Lever {
        lookup: fake_lookup,
        mode,
        counters,
        flush_every,
    }
}

fn run(lever: &Lever<'_>, call: Contact, tally: &mut Tally) -> bool {
    // SAFETY: the test's live point and wrappers.
    unsafe { lever.run(call, tally) }
}

#[test]
fn on_skips_the_lookup_for_a_no_response_pair_whichever_side_the_trigger_is() {
    let bodies = Bodies::new();
    let (solid, trigger) = (
        ObjectWrapper::over(&bodies.solid),
        ObjectWrapper::over(&bodies.trigger),
    );
    let counters = TriggerContactCounters::new();
    let lever = lever(LeverMode::On, &counters, 1);
    let mut tally = Tally::default();
    let mut point = [0u8; POINT_SIZE];
    assert!(!run(
        &lever,
        contact(&mut point, &trigger, &solid),
        &mut tally
    ));
    assert!(!run(
        &lever,
        contact(&mut point, &solid, &trigger),
        &mut tally
    ));
    assert!(!run(
        &lever,
        contact(&mut point, &trigger, &trigger),
        &mut tally
    ));
    assert_eq!(seen(), []);
    assert_eq!(point, [0; POINT_SIZE]);
    assert_eq!(counters.skipped.get(), 3);
    assert_eq!(counters.to_game.get(), 0);
}

#[test]
fn every_other_pair_reaches_the_lookup_with_its_arguments_and_its_answer_in_each_mode() {
    let bodies = Bodies::new();
    let (a, b) = (
        ObjectWrapper::over(&bodies.solid),
        ObjectWrapper::over(&bodies.solid),
    );
    for mode in [LeverMode::On, LeverMode::Check, LeverMode::Off] {
        let counters = TriggerContactCounters::new();
        let lever = lever(mode, &counters, 1);
        let mut tally = Tally::default();
        let mut point = [0u8; POINT_SIZE];
        let call = contact(&mut point, &a, &b);
        assert!(run(&lever, call, &mut tally), "{mode:?}");
        let expected = Seen {
            point: call.point,
            wrappers: call.wrappers,
            parts: call.parts,
            indices: call.indices,
        };
        assert_eq!(seen(), [expected], "{mode:?}");
        assert_eq!(point[COMBINED_FRICTION], 0x3f, "{mode:?}");
        assert_eq!(counters.to_game.get(), 1, "{mode:?}");
        assert_eq!(
            counters.skipped.get() + counters.checked.get(),
            0,
            "{mode:?}"
        );
    }
}

#[test]
fn off_passes_a_no_response_pair_to_the_lookup_too() {
    let bodies = Bodies::new();
    let (solid, trigger) = (
        ObjectWrapper::over(&bodies.solid),
        ObjectWrapper::over(&bodies.trigger),
    );
    let counters = TriggerContactCounters::new();
    let lever = lever(LeverMode::Off, &counters, 1);
    let mut point = [0u8; POINT_SIZE];
    assert!(run(
        &lever,
        contact(&mut point, &trigger, &solid),
        &mut Tally::default()
    ));
    assert_eq!(seen().len(), 1);
    assert_eq!(counters.to_game.get(), 1);
    assert_eq!(counters.skipped.get(), 0);
}

#[test]
fn check_lets_the_lookup_answer_and_counts_its_changes_beyond_friction_and_restitution() {
    let bodies = Bodies::new();
    let (solid, trigger) = (
        ObjectWrapper::over(&bodies.solid),
        ObjectWrapper::over(&bodies.trigger),
    );
    let counters = TriggerContactCounters::new();
    let lever = lever(LeverMode::Check, &counters, 1);
    let mut tally = Tally::default();

    WRITES.set(Writes::Friction);
    let mut point = [0u8; POINT_SIZE];
    assert!(run(
        &lever,
        contact(&mut point, &trigger, &solid),
        &mut tally
    ));
    assert_eq!(point[COMBINED_FRICTION], 0x3f, "the game's write stands");
    assert_eq!(
        (counters.checked.get(), counters.changed_beyond.get()),
        (1, 0)
    );

    WRITES.set(Writes::Normal);
    let mut point = [0u8; POINT_SIZE];
    assert!(run(
        &lever,
        contact(&mut point, &solid, &trigger),
        &mut tally
    ));
    assert_eq!(point[NORMAL], 0x3f, "the game's write stands");
    assert_eq!(
        (counters.checked.get(), counters.changed_beyond.get()),
        (2, 1)
    );

    assert_eq!(seen().len(), 2);
    assert_eq!(counters.skipped.get(), 0);
    assert_eq!(counters.to_game.get(), 0);
}

#[test]
fn the_shared_counters_get_a_thread_s_points_only_every_flush_every_points() {
    let bodies = Bodies::new();
    let (solid, trigger) = (
        ObjectWrapper::over(&bodies.solid),
        ObjectWrapper::over(&bodies.trigger),
    );
    let counters = TriggerContactCounters::new();
    let lever = lever(LeverMode::On, &counters, 3);
    let mut tally = Tally::default();
    let mut point = [0u8; POINT_SIZE];
    run(&lever, contact(&mut point, &trigger, &solid), &mut tally);
    run(&lever, contact(&mut point, &solid, &solid), &mut tally);
    assert_eq!((counters.skipped.get(), counters.to_game.get()), (0, 0));
    run(&lever, contact(&mut point, &solid, &trigger), &mut tally);
    assert_eq!((counters.skipped.get(), counters.to_game.get()), (2, 1));
    assert_eq!((tally.skipped, tally.to_game), (0, 0));
    run(&lever, contact(&mut point, &trigger, &trigger), &mut tally);
    assert_eq!((counters.skipped.get(), counters.to_game.get()), (2, 1));
    assert_eq!((tally.skipped, tally.to_game), (1, 0));
}

#[test]
fn a_thread_s_tally_carries_over_from_call_to_call_until_it_flushes() {
    let counters = TriggerContactCounters::new();
    // Runs on its own thread so no other test's calls share its tally.
    thread::scope(|scope| {
        scope.spawn(|| {
            let bodies = Bodies::new();
            let (solid, trigger) = (
                ObjectWrapper::over(&bodies.solid),
                ObjectWrapper::over(&bodies.trigger),
            );
            let lever = lever(LeverMode::On, &counters, 3);
            let mut point = [0u8; POINT_SIZE];
            for _ in 0..2 {
                // SAFETY: the test's live point and wrappers.
                unsafe { lever.run_on_thread(contact(&mut point, &trigger, &solid)) };
            }
            assert_eq!(counters.skipped.get(), 0);
            // SAFETY: as above.
            unsafe { lever.run_on_thread(contact(&mut point, &solid, &solid)) };
        });
    });
    assert_eq!((counters.skipped.get(), counters.to_game.get()), (2, 1));
}

const LOOKUP: usize = 0x7ff6_0000_1000;
const LEVER: usize = 0x7ffa_0000_2000;
const OTHER: usize = 0x7ffb_0000_3000;

fn global(slot: &mut usize) -> Global {
    Global {
        slot,
        lookup: LOOKUP,
        lever: LEVER,
    }
}

// The game's init as the tests see it: it stores the lookup in the global, here the cell its physics object points at.
unsafe extern "C-unwind" fn fake_init(physics: *mut c_void, _argument: *mut c_void) {
    // SAFETY: the test passes its global cell as the physics object.
    unsafe { physics.cast::<usize>().write(LOOKUP) };
}

#[test]
fn the_init_runs_first_so_its_own_store_is_what_the_lever_takes_over_at_every_world() {
    let counters = TriggerContactCounters::new();
    let mut cell = Box::new(0usize);
    let target = global(&mut cell);
    for world in 1..=2 {
        // SAFETY: the fake init writes only the test's cell, a live heap cell that is never called through.
        unsafe {
            init_then_take_over(
                fake_init,
                target.slot.cast(),
                ptr::null_mut(),
                target,
                &counters,
            );
        }
        assert_eq!(*cell, LEVER, "world {world}");
        assert_eq!(counters.took_over.get(), world);
    }
    assert_eq!(counters.foreign.get() + counters.unwritable.get(), 0);
}

#[test]
fn taking_over_swaps_only_the_game_s_lookup_and_counts_what_the_global_held() {
    let counters = TriggerContactCounters::new();
    let mut cell = Box::new(LOOKUP);
    let target = global(&mut cell);

    // SAFETY: a live heap cell that holds no code and is never called through.
    unsafe { take_over(target, &counters) };
    assert_eq!(*cell, LEVER);
    assert_eq!((counters.took_over.get(), counters.foreign.get()), (1, 0));

    // Two physics inits overlapped on two threads: the other one swapped first, so the global holds the lever.
    // SAFETY: as above.
    unsafe { take_over(target, &counters) };
    assert_eq!(*cell, LEVER);
    assert_eq!((counters.took_over.get(), counters.foreign.get()), (1, 0));

    *cell = OTHER;
    // SAFETY: as above.
    unsafe { take_over(target, &counters) };
    assert_eq!(*cell, OTHER, "another callback is left as it is");
    assert_eq!((counters.took_over.get(), counters.foreign.get()), (1, 1));
    assert_eq!(counters.unwritable.get(), 0);
}

#[test]
fn a_global_that_cannot_be_written_is_not_counted_as_another_callback() {
    let counters = TriggerContactCounters::new();
    let mut cells = [LOOKUP; 2];
    let target = Global {
        slot: cells
            .as_mut_ptr()
            .cast::<u8>()
            .wrapping_add(1)
            .cast::<usize>(),
        lookup: LOOKUP,
        lever: LEVER,
    };
    // SAFETY: the swap refuses the misaligned slot before any access.
    unsafe { take_over(target, &counters) };
    assert_eq!(cells, [LOOKUP; 2]);
    assert_eq!(
        (
            counters.took_over.get(),
            counters.foreign.get(),
            counters.unwritable.get()
        ),
        (0, 0, 1)
    );
}
