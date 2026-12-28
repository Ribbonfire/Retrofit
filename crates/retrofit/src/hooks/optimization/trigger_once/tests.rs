use std::cell::Cell;
use std::ptr;

use super::touch::tests::no_water;
use super::*;
use crate::game::bullet::contact::test_proxies::{CHARACTER_VTABLE, TestProxy, WATER_VTABLE};
use crate::game::bullet::ghost::test_ghosts::TestGhost;
use crate::game::bullet::islands::NO_CONTACT_RESPONSE;
use crate::game::bullet::islands::test_objects::body_with_flags;

const INFO: *const c_void = 0x1100 as *const c_void;
const RESULT: *mut c_void = 0x2200 as *mut c_void;

type Seen = (*mut CompoundAlgorithm, [*const ObjectWrapper; 2]);

thread_local! {
    static SEEN: Cell<Vec<Seen>> = const { Cell::new(Vec::new()) };
}

// Stands in for the game's processCollision and records its arguments.
unsafe extern "C-unwind" fn fake_process(
    algorithm: *mut CompoundAlgorithm,
    wrapper0: *const ObjectWrapper,
    wrapper1: *const ObjectWrapper,
    info: *const c_void,
    result: *mut c_void,
) {
    assert_eq!((info, result), (INFO, RESULT));
    let mut seen = SEEN.take();
    seen.push((algorithm, [wrapper0, wrapper1]));
    SEEN.set(seen);
}

// These tests have no water that `find_water` knows, so the lever never asks for a pair's points.
unsafe extern "C-unwind" fn never_asked(_: *mut CompoundAlgorithm, _: *mut c_void) {
    unreachable!("a pair of no known water");
}

/// A creation, the trigger it touches, and one call for the pair.
#[derive(Clone, Copy)]
struct Scene {
    parts: i32,
    swapped: bool,
    creation_flags: i32,
    /// The compound is a child of the creation's own compound.
    nested: bool,
    trigger_vtable: usize,
    /// The trigger's list holds the creation.
    listed: bool,
    /// The call comes from the trigger's own list.
    own: bool,
}

const AFLOAT: Scene = Scene {
    parts: MIN_PARTS,
    swapped: false,
    creation_flags: 0,
    nested: false,
    trigger_vtable: WATER_VTABLE,
    listed: true,
    own: false,
};

impl Scene {
    // Runs one call and returns whether the game's function ran with the same arguments.
    fn reaches_the_game(
        self,
        mode: LeverMode,
        counters: &TriggerOnceCounters,
        watch: &Watch,
    ) -> bool {
        // SAFETY: every field is a byte array, a bool, an integer or a raw pointer.
        let (mut algorithm, mut others, mut shape) = unsafe {
            (
                mem::zeroed::<CompoundAlgorithm>(),
                mem::zeroed::<CompoundAlgorithm>(),
                mem::zeroed::<CompoundShape>(),
            )
        };
        algorithm.swapped = self.swapped;
        shape.children.set_size(self.parts);
        let body = body_with_flags(self.creation_flags);
        let bystander = body_with_flags(0);
        let proxy = TestProxy::with_vtable(self.trigger_vtable);
        let own = if self.own {
            &raw mut algorithm
        } else {
            &raw mut others
        };
        let mut held = vec![(&bystander, ptr::null_mut())];
        if self.listed {
            held.push((&body, own.cast()));
        }
        let ghost = TestGhost::holding(&held, proxy.pointer());
        let whole = ObjectWrapper::over(&body);
        let creation = if self.nested {
            ObjectWrapper::part_of(&body, &whole)
        } else {
            ObjectWrapper::over(&body)
        }
        .with_shape(ptr::from_ref(&shape).cast());
        let trigger = ObjectWrapper::over(ghost.object());
        let mut wrappers = [ptr::from_ref(&creation), ptr::from_ref(&trigger)];
        if self.swapped {
            wrappers.reverse();
        }
        let lever = Lever {
            process: fake_process,
            manifolds: never_asked,
            water_vtable: WATER_VTABLE,
            mode,
            counters,
            watch,
            game: &no_water(),
            anchors: &Anchors::new(),
        };
        let call = Call {
            algorithm: &raw mut algorithm,
            wrappers,
            info: INFO,
            result: RESULT,
        };
        // SAFETY: the test's live algorithm, wrappers, bodies, proxy and list.
        unsafe { lever.run(call) };
        let left_out = watch.misses(LeverMode::Check, call.algorithm);
        assert_eq!(
            left_out,
            mode == LeverMode::Check && counters.left_out.get() == 1
        );
        let seen = SEEN.take();
        // The game drops an outdated algorithm's children before it runs it again.
        assert_eq!(algorithm.revision == OUTDATED, seen.is_empty());
        assert!(seen.is_empty() || seen == [(call.algorithm, wrappers)]);
        !seen.is_empty()
    }

    fn on(self) -> (bool, u64, u64) {
        let counters = TriggerOnceCounters::new();
        let ran = self.reaches_the_game(LeverMode::On, &counters, &Watch::new());
        (ran, counters.left_out.get(), counters.own.get())
    }
}

#[test]
fn on_leaves_the_step_s_call_out_and_makes_the_water_s_own() {
    for swapped in [false, true] {
        let step = Scene { swapped, ..AFLOAT };
        assert_eq!(step.on(), (false, 1, 0));
        assert_eq!(Scene { own: true, ..step }.on(), (true, 0, 1));
    }
}

#[test]
fn on_leaves_everything_else_to_the_game() {
    let to_game = (true, 0, 0);
    let cases = [
        Scene {
            parts: MIN_PARTS - 1,
            ..AFLOAT
        },
        Scene {
            trigger_vtable: CHARACTER_VTABLE,
            ..AFLOAT
        },
        Scene {
            creation_flags: NO_CONTACT_RESPONSE,
            ..AFLOAT
        },
        Scene {
            nested: true,
            ..AFLOAT
        },
        Scene {
            listed: false,
            ..AFLOAT
        },
    ];
    for case in cases {
        assert_eq!(case.on(), to_game);
    }
}

#[test]
fn a_solid_body_with_the_water_s_proxy_is_not_the_water() {
    let proxy = TestProxy::with_vtable(WATER_VTABLE);
    let mut solid = body_with_flags(0);
    solid.set_user_pointer(proxy.pointer());
    let body = body_with_flags(0);
    // SAFETY: every field is a byte array, a bool, an integer or a raw pointer.
    let (mut algorithm, mut shape) = unsafe {
        (
            mem::zeroed::<CompoundAlgorithm>(),
            mem::zeroed::<CompoundShape>(),
        )
    };
    shape.children.set_size(MIN_PARTS);
    let creation = ObjectWrapper::over(&body).with_shape(ptr::from_ref(&shape).cast());
    let other = ObjectWrapper::over(&solid);
    let counters = TriggerOnceCounters::new();
    let lever = Lever {
        process: fake_process,
        manifolds: never_asked,
        water_vtable: WATER_VTABLE,
        mode: LeverMode::On,
        counters: &counters,
        watch: &Watch::new(),
        game: &no_water(),
        anchors: &Anchors::new(),
    };
    let call = Call {
        algorithm: &raw mut algorithm,
        wrappers: [&creation, &other],
        info: INFO,
        result: RESULT,
    };
    // SAFETY: the test's live algorithm, wrappers, bodies and proxy. The pair list of a solid body is never read.
    unsafe { lever.run(call) };
    assert_eq!(SEEN.take().len(), 1);
    assert_eq!(counters.left_out.get(), 0);
}

#[test]
fn check_makes_every_call_and_remembers_what_on_would_leave_out() {
    let counters = TriggerOnceCounters::new();
    assert!(AFLOAT.reaches_the_game(LeverMode::Check, &counters, &Watch::new()));
    assert_eq!((counters.left_out.get(), counters.own.get()), (1, 0));
    let counters = TriggerOnceCounters::new();
    let own = Scene {
        own: true,
        ..AFLOAT
    };
    assert!(own.reaches_the_game(LeverMode::Check, &counters, &Watch::new()));
    assert_eq!((counters.left_out.get(), counters.own.get()), (0, 1));
}

#[test]
fn an_address_that_comes_back_for_another_pair_is_forgotten() {
    let watch = Watch::new();
    let [first, second] = [0x100, 0x200].map(ptr::without_provenance_mut::<CompoundAlgorithm>);
    watch.note(first, true);
    watch.note(second, true);
    watch.note(first, false);
    assert!(!watch.misses(LeverMode::Check, first));
    assert!(watch.misses(LeverMode::Check, second));
}

#[test]
fn what_was_noted_before_a_pause_is_forgotten() {
    let watch = Watch::new();
    let algorithm = ptr::without_provenance_mut::<CompoundAlgorithm>(0x100);
    watch.note(algorithm, true);
    assert!(!watch.misses(LeverMode::Off, algorithm));
    assert!(!watch.misses(LeverMode::Check, algorithm));
}

#[test]
fn off_reads_nothing_and_goes_to_the_game() {
    let counters = TriggerOnceCounters::new();
    let lever = Lever {
        process: fake_process,
        manifolds: never_asked,
        water_vtable: WATER_VTABLE,
        mode: LeverMode::Off,
        counters: &counters,
        watch: &Watch::new(),
        game: &no_water(),
        anchors: &Anchors::new(),
    };
    let call = Call {
        algorithm: ptr::null_mut(),
        wrappers: [ptr::null(); 2],
        info: INFO,
        result: RESULT,
    };
    // SAFETY: off mode passes the arguments on without reading them, and the fake only records them.
    unsafe { lever.run(call) };
    assert_eq!(SEEN.take(), [(ptr::null_mut(), [ptr::null(); 2])]);
    assert_eq!((counters.left_out.get(), counters.own.get()), (0, 0));
}
