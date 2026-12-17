use std::cell::Cell;
use std::ptr;

use super::*;

// What the decision reads from the game, in memory of the test's own: the three tick counters, a hinge's angle (the
// fake getHingeAngle reads it at the hinge's address) and a joint, laid out as the game lays them out. Leaked, and
// reached only through raw pointers.
struct Game {
    counters: *mut u32,
    angle: *mut f32,
    joint: *mut u8,
}

const JOINT_LEN: usize = 0x120;

impl Game {
    fn new() -> Self {
        Self {
            counters: Box::into_raw(Box::new([0u32; 6])).cast(),
            angle: Box::into_raw(Box::new(0.0f32)),
            joint: Box::into_raw(Box::new([0u8; JOINT_LEN])).cast(),
        }
    }

    fn bearing(angle_mode: u8) -> Self {
        let game = Self::new();
        let layout = &BEARING;
        game.put(layout.speed, &0.0f32.to_le_bytes());
        game.put(layout.impulse, &5.0f32.to_le_bytes());
        game.put(layout.angle_mode, &[angle_mode]);
        game.put(layout.target, &0.0f64.to_le_bytes());
        game
    }

    fn piston() -> Self {
        let game = Self::new();
        let layout = &PISTON;
        game.put(layout.length, &4.0f32.to_le_bytes());
        game.put(layout.force, &1000.0f32.to_le_bytes());
        game.put(layout.target, &5.0f32.to_le_bytes());
        game.put(layout.speed, &1.0f32.to_le_bytes());
        game
    }

    fn put(&self, offset: usize, bytes: &[u8]) {
        assert!(offset + bytes.len() <= JOINT_LEN);
        // SAFETY: inside the joint's leaked buffer, which only raw pointers reach.
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), self.joint.add(offset), bytes.len()) };
    }

    // Counters that make the tick `tick`: [+0] - [+8] + [+0x14] + 1.
    fn at_tick(&self, tick: u32) {
        self.set_counters(tick.wrapping_sub(1), 0, 0);
    }

    fn set_counters(&self, plus: u32, minus: u32, base: u32) {
        // SAFETY: indices 0, 2 and 5 of the leaked six, which only raw pointers reach.
        unsafe {
            self.counters.write(plus);
            self.counters.add(2).write(minus);
            self.counters.add(5).write(base);
        }
    }

    fn joint(&self) -> usize {
        self.joint as usize
    }

    fn hinge(&self) -> usize {
        self.angle as usize
    }

    fn hold(&self, dropping: bool) -> Hold {
        Hold {
            dropping,
            tick_counters: self.counters as usize,
            hinge_angle: angle_at,
            joints: Mutex::new(Joints::default()),
        }
    }
}

// The fake getHingeAngle: the hinge is the address of its angle.
unsafe extern "C" fn angle_at(hinge: usize) -> f32 {
    // SAFETY: the tests pass Game::hinge, a leaked f32.
    unsafe { (hinge as *const f32).read() }
}

fn decide(hold: &Hold, counters: &HoldCounters, kind: u32, game: &Game) -> bool {
    let (joint, hinge) = match kind {
        thunk::PISTON => (game.joint(), 0),
        _ => (game.joint(), game.hinge()),
    };
    // SAFETY: the game's memory above, laid out as BEARING and PISTON say.
    unsafe { hold.decide(kind, joint, hinge, counters) }
}

#[test]
fn the_tick_is_the_counters_sum_wrapping_as_the_games_u32s_do() {
    let game = Game::new();
    let hold = game.hold(true);
    game.set_counters(5, 10, 7);
    assert_eq!(hold.tick(), 3);
    game.set_counters(u32::MAX, 0, 0);
    assert_eq!(hold.tick(), 0);
}

#[test]
fn a_still_bearing_has_both_its_wakes_dropped_once_its_window_is_covered() {
    let game = Game::bearing(1);
    let hold = game.hold(true);
    let counters = HoldCounters::new();
    for tick in 1..=rule::WINDOW_TICKS {
        game.at_tick(tick);
        assert!(
            !decide(&hold, &counters, thunk::BEARING_A, &game),
            "tick {tick}"
        );
        assert!(
            !decide(&hold, &counters, thunk::BEARING_B, &game),
            "tick {tick}"
        );
    }
    game.at_tick(rule::WINDOW_TICKS + 1);
    assert!(decide(&hold, &counters, thunk::BEARING_A, &game));
    assert!(decide(&hold, &counters, thunk::BEARING_B, &game));
    assert_eq!(counters.bearing_judged.get(), 81);
    assert_eq!(counters.bearing_second.get(), 81);
    assert_eq!(counters.bearing_holding.get(), 1);
    assert_eq!(counters.bearing_dropped.get(), 2);
    assert_eq!(counters.snapshot(), {
        let expected = HoldCounters::new();
        for _ in 0..81 {
            expected.bearing_judged.bump();
            expected.bearing_second.bump();
        }
        expected.bearing_holding.bump();
        expected.bearing_dropped.bump();
        expected.bearing_dropped.bump();
        expected.set_joints(1, 0);
        expected.snapshot()
    });

    // The hinge turns at the next tick: the joint moved, and both wakes go to the game.
    game.at_tick(rule::WINDOW_TICKS + 2);
    // SAFETY: the leaked angle.
    unsafe { game.angle.write(0.5) };
    assert!(!decide(&hold, &counters, thunk::BEARING_A, &game));
    assert!(!decide(&hold, &counters, thunk::BEARING_B, &game));
}

#[test]
fn measure_judges_as_on_does_and_drops_nothing() {
    let game = Game::bearing(1);
    let hold = game.hold(false);
    let counters = HoldCounters::new();
    for tick in 1..=rule::WINDOW_TICKS + 1 {
        game.at_tick(tick);
        assert!(!decide(&hold, &counters, thunk::BEARING_A, &game));
        assert!(!decide(&hold, &counters, thunk::BEARING_B, &game));
    }
    assert_eq!(counters.bearing_holding.get(), 1);
    assert_eq!(counters.bearing_dropped.get(), 0);
}

#[test]
fn a_still_piston_has_its_wake_dropped_and_counted_as_a_piston() {
    let game = Game::piston();
    let hold = game.hold(true);
    let counters = HoldCounters::new();
    let dropped: Vec<bool> = (1..=rule::WINDOW_TICKS + 1)
        .map(|tick| {
            game.at_tick(tick);
            decide(&hold, &counters, thunk::PISTON, &game)
        })
        .collect();
    assert_eq!(dropped.iter().position(|&d| d), Some(80));
    assert_eq!(counters.piston_judged.get(), 81);
    assert_eq!(counters.piston_dropped.get(), 1);
    assert_eq!(counters.bearing_judged.get(), 0);
}

#[test]
fn a_piston_with_another_id_at_the_same_address_is_judged_from_its_own_start() {
    let game = Game::piston();
    let hold = game.hold(true);
    let counters = HoldCounters::new();
    let mut dropped_at = |tick: u32| {
        game.at_tick(tick);
        decide(&hold, &counters, thunk::PISTON, &game)
    };
    assert!((1..=81).any(&mut dropped_at));
    game.put(PISTON.id, &9u32.to_le_bytes());
    assert!(!(82..=161).any(&mut dropped_at));
    assert!(dropped_at(162));
}

#[test]
fn a_velocity_bearing_a_hold_loop_sent_is_counted_as_held_by_its_setpoint() {
    let counters = HoldCounters::new();
    for (sent_by_a_loop, by_setpoint) in [(true, 1), (false, 0)] {
        let game = Game::bearing(0);
        let hold = game.hold(true);
        motor_sender::note(game.joint(), sent_by_a_loop);
        let (holding, setpoint) = (
            counters.bearing_holding.get(),
            counters.bearing_by_setpoint.get(),
        );
        for tick in 1..=rule::WINDOW_TICKS + 1 {
            game.at_tick(tick);
            decide(&hold, &counters, thunk::BEARING_A, &game);
        }
        assert_eq!(counters.bearing_holding.get() - holding, 1);
        assert_eq!(counters.bearing_by_setpoint.get() - setpoint, by_setpoint);
    }
}

#[test]
fn a_world_load_starts_the_hold_over_and_is_counted() {
    let game = Game::bearing(1);
    let hold = game.hold(true);
    let counters = HoldCounters::new();
    for tick in 5000..=5000 + rule::WINDOW_TICKS {
        game.at_tick(tick);
        decide(&hold, &counters, thunk::BEARING_A, &game);
    }
    assert_eq!(counters.bearing_holding.get(), 1);
    game.at_tick(1);
    assert!(!decide(&hold, &counters, thunk::BEARING_A, &game));
    assert!(
        counters
            .snapshot()
            .line(crate::config::HoldMode::On)
            .ends_with("; 1 joints tracked (started over at 1 world load(s))")
    );
}

#[test]
fn an_unknown_kind_keeps_the_wake() {
    let game = Game::bearing(1);
    let hold = game.hold(true);
    let counters = HoldCounters::new();
    game.at_tick(1);
    assert!(!decide(&hold, &counters, 3, &game));
    assert_eq!(counters.snapshot(), {
        let expected = HoldCounters::new();
        expected.snapshot()
    });
}

#[test]
fn a_panic_keeps_the_wake_and_turns_the_hold_off_for_good() {
    let (off, paused) = (AtomicBool::new(false), AtomicBool::new(false));
    let counters = HoldCounters::new();
    assert!(guarded(&off, &paused, &counters, || true));
    assert!(!guarded(&off, &paused, &counters, || panic!(
        "a bug in the decision"
    )));
    assert!(off.load(Ordering::Relaxed));
    assert_eq!(counters.panicked.get(), 1);
    assert!(!guarded(&off, &paused, &counters, || true));
    assert_eq!(counters.kept_off.get(), 1);
}

#[test]
fn the_players_switch_keeps_every_wake_while_off_and_the_hold_decides_again_once_on() {
    let (off, paused) = (AtomicBool::new(false), AtomicBool::new(true));
    let counters = HoldCounters::new();
    assert!(!guarded(&off, &paused, &counters, || unreachable!(
        "the decision runs while the player has the speed-ups off"
    )));
    assert_eq!(
        (counters.kept_off.get(), counters.kept_paused.get()),
        (0, 1)
    );
    paused.store(false, Ordering::Relaxed);
    assert!(guarded(&off, &paused, &counters, || true));
    assert!(
        !off.load(Ordering::Relaxed),
        "the player's switch throws nothing"
    );
}

thread_local! {
    static ASKED: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "C" fn never_asked(_kind: u32, _joint: usize, _hinge: usize) -> bool {
    ASKED.set(true);
    true
}

#[test]
fn a_patched_entry_runs_activate_for_other_callers_and_refuses_a_second_patch() {
    // Before the entry is patched, so the leaf's own bytes are read.
    let bytes = test_activate::bytes();
    let entry = test_activate::entry();
    let decide: DecideFn = never_asked;
    // Inside the leaf, where no call returns.
    let targets = thunk::Targets {
        decide: decide as usize,
        bearing_a_return: entry + 1,
        bearing_b_return: entry + 2,
        piston_return: entry + 3,
    };
    // SAFETY: nothing else calls the leaf, so no thread runs it while its entry is written.
    let stub = unsafe { patch_entry(entry, bytes, targets) }.expect("patched");
    // SAFETY: the published stub, which runs on past the watched range.
    let after = unsafe { std::slice::from_raw_parts(stub.end as *const u8, bytes.len()) };
    assert_eq!(after, bytes, "the watch leaves out activate's copy");

    // SAFETY: the leaf, now the stub's way in: activate(body, forceActivation).
    let activate = unsafe { mem::transmute::<usize, extern "C" fn(*mut u8, u32)>(entry) };
    let mut body = [0u8; 0x100];
    body[0xf8..0xfc].copy_from_slice(&2u32.to_le_bytes());
    body[0xfc..0x100].copy_from_slice(&1.5f32.to_le_bytes());
    activate(body.as_mut_ptr(), 0);
    assert_eq!(body[0xf8..0xfc], 1u32.to_le_bytes(), "activated");
    assert_eq!(body[0xfc..0x100], [0; 4], "deactivation time cleared");
    assert!(!ASKED.get());

    // SAFETY: refused before anything is written.
    let again = unsafe { patch_entry(entry, bytes, targets) }
        .expect_err("it jumps already")
        .to_string();
    assert!(
        again.ends_with(&format!("already jumps to {:#x}", stub.start)),
        "{again}"
    );
}
