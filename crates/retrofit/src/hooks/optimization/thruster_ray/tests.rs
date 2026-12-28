use super::*;

const PLAYING: u8 = 0;
const FADING: u8 = 1;

/// A thruster with its two effects, and what the test step does after the ray. The thruster comes first, so a pointer
/// to it is a pointer to the scene.
#[repr(C)]
struct Scene {
    thruster: Thruster,
    /// Flags of a strike instance the step starts after its ray, which a wrong skip would miss.
    starts: Option<u8>,
    answer: Cell<Option<bool>>,
    flags: [u8; 2],
}

fn effect(flags: &[u8], state: u8) -> Effect {
    let ends = flags.as_ptr_range();
    let mut effect = Effect::untold();
    (effect.first, effect.last) = (ends.start, ends.end);
    effect.state = state;
    effect
}

unsafe extern "C-unwind" fn plays(effect: *const Effect) -> bool {
    // SAFETY: an effect of the tests.
    unsafe {
        let Effect {
            first, last, state, ..
        } = &*effect;
        let flags = std::slice::from_raw_parts(*first, last.offset_from_unsigned(*first));
        state & GONE == 0 && flags.iter().any(|flags| flags & 5 == 0)
    }
}

unsafe extern "C-unwind" fn no_step(_: *const Thruster) {}

unsafe extern "C-unwind" fn no_ray(
    _: *mut c_void,
    _: *const c_void,
    _: *mut c_void,
    _: usize,
    _: u32,
    _: u8,
) -> bool {
    unreachable!("the tests send the ray themselves")
}

const GAME: Game = Game {
    step: no_step,
    ray: no_ray,
    plays,
};

thread_local! {
    static COUNTED: ThrusterRayCounters = const { ThrusterRayCounters::new() };
    static MODE: Cell<LeverMode> = const { Cell::new(LeverMode::On) };
    static SENT: Cell<u32> = const { Cell::new(0) };
}

/// A step that casts one ray, which the game answers with no hit.
unsafe extern "C-unwind" fn one_ray(thruster: *const Thruster) {
    // SAFETY: the test's scene begins with its thruster.
    unsafe {
        let scene = thruster.cast::<Scene>().cast_mut();
        let answer = COUNTED.with(|counters| {
            ray(&GAME, MODE.get(), counters, || {
                SENT.set(SENT.get() + 1);
                false
            })
        });
        (*scene).answer.set(Some(answer));
        if let Some(flags) = (*scene).starts {
            let strike = (*scene).thruster.strike.cast_mut();
            (*scene).flags = [flags; 2];
            (*strike).first = (&raw const (*scene).flags).cast();
            (*strike).last = (*strike).first.add(1);
        }
    }
}

/// Runs one step of a thruster with these effects. Returns the answer to its ray, how many rays the game cast, and the
/// counters: rays, left out, equal, differed.
fn one_step(
    mode: LeverMode,
    flame: Option<&Effect>,
    strike: Option<&mut Effect>,
    starts: Option<u8>,
) -> (bool, u32, [u64; 4]) {
    let mut scene = Scene {
        thruster: Thruster {
            _before: [0; _],
            flame: flame.map_or(ptr::null(), ptr::from_ref),
            _flame_count: 0,
            strike: strike.map_or(ptr::null(), |strike| ptr::from_mut(strike).cast_const()),
        },
        starts,
        answer: Cell::new(None),
        flags: [0; 2],
    };
    MODE.set(mode);
    SENT.set(0);
    let game = Game {
        step: one_ray,
        ..GAME
    };
    let read = || {
        COUNTED.with(|c| [&c.rays, &c.left_out, &c.equal, &c.differed].map(|counter| counter.get()))
    };
    let before = read();
    // SAFETY: the scene lives in this function, and the pointer covers all of it.
    COUNTED.with(|counters| unsafe { step(&game, counters, (&raw mut scene).cast()) });
    assert!(STEP.get().thruster.is_null());
    let after = read();
    let counted = std::array::from_fn(|at| after[at] - before[at]);
    (scene.answer.get().expect("a ray"), SENT.get(), counted)
}

#[test]
fn a_thruster_with_nothing_to_show_sends_no_ray_and_takes_a_hit_of_no_kind() {
    for ended in [&[][..], &[ENDED], &[ENDED | FADING, ENDED]] {
        let flame = effect(ended, 0);
        let mut strike = effect(ended, 0);
        assert_eq!(
            one_step(LeverMode::On, Some(&flame), Some(&mut strike), None),
            (true, 0, [1, 1, 0, 0])
        );
    }
    assert_eq!(
        one_step(LeverMode::On, None, None, None),
        (true, 0, [1, 1, 0, 0])
    );
}

#[test]
fn a_flame_that_plays_or_a_strike_that_plays_or_fades_out_needs_the_ray() {
    let still = [ENDED];
    for flags in [&[PLAYING][..], &[ENDED, PLAYING]] {
        let flame = effect(flags, 0);
        let mut strike = effect(&still, 0);
        assert_eq!(
            one_step(LeverMode::On, Some(&flame), Some(&mut strike), None),
            (false, 1, [1, 0, 0, 0])
        );
    }
    for flags in [&[PLAYING][..], &[FADING], &[ENDED, FADING]] {
        let flame = effect(&still, 0);
        let mut strike = effect(flags, 0);
        assert_eq!(
            one_step(LeverMode::On, Some(&flame), Some(&mut strike), None),
            (false, 1, [1, 0, 0, 0])
        );
    }
}

#[test]
fn an_effect_the_game_is_done_with_shows_nothing_whatever_its_instances_say() {
    let flame = effect(&[PLAYING], GONE);
    let mut strike = effect(&[PLAYING], GONE | 1);
    assert_eq!(
        one_step(LeverMode::On, Some(&flame), Some(&mut strike), None),
        (true, 0, [1, 1, 0, 0])
    );
}

#[test]
fn check_mode_sends_every_ray_and_counts_one_whose_effect_shows() {
    let still = [ENDED];
    let flame = effect(&still, 0);
    for (starts, compared) in [
        (None, [1, 0]),
        (Some(ENDED), [1, 0]),
        (Some(PLAYING), [0, 1]),
        (Some(FADING), [0, 1]),
    ] {
        let mut strike = effect(&still, 0);
        assert_eq!(
            one_step(LeverMode::Check, Some(&flame), Some(&mut strike), starts),
            (false, 1, [1, 1, compared[0], compared[1]])
        );
    }
}

#[test]
fn the_lever_off_and_a_ray_outside_of_a_step_are_the_game_s() {
    let flame = effect(&[], 0);
    let mut strike = effect(&[], 0);
    assert_eq!(
        one_step(LeverMode::Off, Some(&flame), Some(&mut strike), None),
        (false, 1, [0; 4])
    );
    let counters = ThrusterRayCounters::new();
    // SAFETY: no step is running on this thread.
    let answer = unsafe { ray(&GAME, LeverMode::On, &counters, || false) };
    assert_eq!((answer, counters.rays.get()), (false, 0));
}
