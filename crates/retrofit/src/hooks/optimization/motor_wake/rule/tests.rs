use std::f64::consts::PI;
use std::path::PathBuf;

use super::*;

const JOINT: usize = 0x1000;
const PISTON: Kind = Kind::Piston { id: 7 };

fn bearing(speed: f32, impulse: f32, angle_mode: u8, target: f64) -> Command {
    Command::from(&BearingMotor {
        speed,
        impulse: impulse.to_le_bytes(),
        angle_mode,
        target,
    })
}

fn piston(force: f32, target: f32) -> Command {
    Command::from(&PistonMotor {
        force: force.to_le_bytes(),
        target,
        speed: 1.0,
        length: 0.0,
        id: 7,
    })
}

// A bearing in angle mode (not velocity mode), so rule v2 never applies.
fn steady_bearing() -> Command {
    bearing(0.0, 5.0, 1, 0.0)
}

// Judges JOINT as a bearing at every tick in `ticks`, with its angle from `angle(tick)`; returns the judgements.
fn run_bearing(
    joints: &mut Joints,
    ticks: std::ops::RangeInclusive<u32>,
    command: impl Fn(u32) -> Command,
    angle: impl Fn(u32) -> f64,
    loop_sent: bool,
) -> Vec<Judgement> {
    ticks
        .map(|tick| {
            joints.judge(
                JOINT,
                Kind::Bearing,
                tick,
                &command(tick),
                angle(tick),
                loop_sent,
            )
        })
        .collect()
}

fn run_piston(
    joints: &mut Joints,
    ticks: std::ops::RangeInclusive<u32>,
    command: impl Fn(u32) -> Command,
    length: impl Fn(u32) -> f64,
) -> Vec<Judgement> {
    ticks
        .map(|tick| joints.judge(JOINT, PISTON, tick, &command(tick), length(tick), false))
        .collect()
}

fn first_holding(judgements: &[Judgement], first_tick: u32) -> Option<u32> {
    judgements
        .iter()
        .position(|j| j.holding)
        .map(|at| first_tick + at as u32)
}

#[test]
fn a_still_bearing_holds_once_its_window_covers_80_ticks() {
    let mut joints = Joints::default();
    let judged = run_bearing(&mut joints, 1..=100, |_| steady_bearing(), |_| 0.3, false);
    assert_eq!(first_holding(&judged, 1), Some(1 + WINDOW_TICKS));
    assert!(!judged[79].covered && judged[80].covered);
    assert!(judged[80..].iter().all(|j| j.holding && !j.by_setpoint));
}

#[test]
fn a_bearing_that_moves_just_over_d_per_window_never_holds_and_one_just_under_does() {
    let ticks = f64::from(WINDOW_TICKS);
    let mut moving = Joints::default();
    let judged = run_bearing(
        &mut moving,
        1..=200,
        |_| steady_bearing(),
        |tick| 1.01 * D * f64::from(tick) / ticks,
        false,
    );
    assert_eq!(first_holding(&judged, 1), None);
    let mut creeping = Joints::default();
    let judged = run_bearing(
        &mut creeping,
        1..=200,
        |_| steady_bearing(),
        |tick| 0.99 * D * f64::from(tick) / ticks,
        false,
    );
    assert!(judged[100..].iter().all(|j| j.holding));
}

#[test]
fn a_forgotten_joint_starts_its_window_over_and_no_world_load_is_counted() {
    let mut joints = Joints::default();
    let judged = run_bearing(&mut joints, 1..=100, |_| steady_bearing(), |_| 0.3, false);
    assert!(judged[99].holding);
    joints.forget();
    assert_eq!((joints.len(), joints.worlds_left()), (0, 0));
    let after = run_bearing(&mut joints, 101..=200, |_| steady_bearing(), |_| 0.3, false);
    assert_eq!(first_holding(&after, 101), Some(101 + WINDOW_TICKS));
}

#[test]
fn the_angle_unwraps_across_plus_and_minus_pi() {
    let mut joints = Joints::default();
    let near_pi = |tick: u32| {
        if tick.is_multiple_of(2) {
            PI - 0.001
        } else {
            -PI + 0.001
        }
    };
    let judged = run_bearing(&mut joints, 1..=100, |_| steady_bearing(), near_pi, false);
    assert!(judged[80..].iter().all(|j| j.holding), "a 0.002 rad wobble");
}

#[test]
fn a_strength_change_restarts_the_80_ticks() {
    let mut joints = Joints::default();
    let command = |tick| bearing(0.0, if tick < 50 { 5.0 } else { 6.0 }, 1, 0.0);
    let judged = run_bearing(&mut joints, 1..=200, command, |_| 0.0, false);
    assert_eq!(first_holding(&judged, 1), Some(50 + WINDOW_TICKS));
    let mode = |tick| bearing(0.0, 5.0, if tick < 50 { 1 } else { 2 }, 0.0);
    let mut by_mode = Joints::default();
    let judged = run_bearing(&mut by_mode, 1..=200, mode, |_| 0.0, false);
    assert_eq!(first_holding(&judged, 1), Some(50 + WINDOW_TICKS));
}

#[test]
fn speed_may_spread_d_per_window_seconds_and_target_d_but_no_more() {
    let speed_limit = (D / WINDOW_SECONDS) as f32;
    for (speed_step, holds) in [(speed_limit * 0.99, true), (speed_limit * 1.01, false)] {
        let mut joints = Joints::default();
        let command = |tick: u32| {
            bearing(
                if tick.is_multiple_of(2) {
                    speed_step
                } else {
                    0.0
                },
                5.0,
                1,
                0.0,
            )
        };
        let judged = run_bearing(&mut joints, 1..=100, command, |_| 0.0, false);
        assert_eq!(judged[99].holding, holds, "speed spread {speed_step}");
    }
    for (target_step, holds) in [(D * 0.99, true), (D * 1.01, false)] {
        let mut joints = Joints::default();
        let command = |tick: u32| {
            bearing(
                0.0,
                5.0,
                1,
                if tick.is_multiple_of(2) {
                    target_step
                } else {
                    0.0
                },
            )
        };
        let judged = run_bearing(&mut joints, 1..=100, command, |_| 0.0, false);
        assert_eq!(judged[99].holding, holds, "target spread {target_step}");
    }
}

// The comparisons at exactly d: the angle must stay under d, while the target may spread by d and the speed by d / 2 s.
// The game's f32 speeds never land on d / 2 s exactly; the command is built here to pin down the comparison itself.
#[test]
fn at_exactly_d_the_angle_no_longer_holds_while_the_target_and_speed_still_do() {
    let alternate = |value: f64| move |tick: u32| if tick.is_multiple_of(2) { value } else { 0.0 };
    let holding = |command: &dyn Fn(u32) -> Command, angle: &dyn Fn(u32) -> f64| {
        let mut joints = Joints::default();
        run_bearing(&mut joints, 1..=100, command, angle, false)[99].holding
    };
    let unchanged = |_: u32| steady_bearing();
    assert!(!holding(&unchanged, &alternate(D)), "an angle spread of d");
    assert!(holding(&unchanged, &alternate(D.next_down())));
    let target = |tick: u32| bearing(0.0, 5.0, 1, alternate(D)(tick));
    assert!(holding(&target, &|_| 0.0), "a target spread of d");
    let speed = |tick: u32| Command {
        speed: alternate(D / WINDOW_SECONDS)(tick),
        ..steady_bearing()
    };
    assert!(holding(&speed, &|_| 0.0), "a speed spread of d / 2 s");
}

// The game's hold loops send speed = (setpoint - angle) * 40 every tick: the speed wobbles with the angle's noise
// while the implied setpoint, angle + speed x 0.025 s, stays put.
#[test]
fn a_loop_held_velocity_bearing_is_judged_by_its_setpoint_under_rule_v2() {
    let angle = |tick: u32| {
        if tick.is_multiple_of(2) {
            0.002
        } else {
            -0.002
        }
    };
    let loop_speed = |tick: u32| ((0.0 - angle(tick)) * 40.0) as f32;
    let velocity = |tick| bearing(loop_speed(tick), 5.0, 0, 0.0);

    let mut sent = Joints::default();
    let judged = run_bearing(&mut sent, 1..=100, velocity, angle, true);
    assert!(judged[80..].iter().all(|j| j.holding && j.by_setpoint));

    let mut unknown_sender = Joints::default();
    let judged = run_bearing(&mut unknown_sender, 1..=100, velocity, angle, false);
    assert!(
        judged.iter().all(|j| !j.holding && !j.by_setpoint),
        "speed spread 0.16 > d/2"
    );

    let angle_mode = |tick| bearing(loop_speed(tick), 5.0, 1, 0.0);
    let mut not_velocity = Joints::default();
    let judged = run_bearing(&mut not_velocity, 1..=100, angle_mode, angle, true);
    assert!(judged.iter().all(|j| !j.holding && !j.by_setpoint));

    // Standing still while the loop's speed swings by 1 rad/s: its setpoint moves 0.025 rad, more than d.
    let swinging = |tick: u32| bearing(if tick.is_multiple_of(2) { 1.0 } else { 0.0 }, 5.0, 0, 0.0);
    let mut moving_setpoint = Joints::default();
    let judged = run_bearing(&mut moving_setpoint, 1..=100, swinging, |_| 0.0, true);
    assert!(judged.iter().all(|j| !j.holding && j.by_setpoint));
}

#[test]
fn the_second_wake_takes_the_first_ones_decision_in_the_same_tick_only() {
    let mut joints = Joints::default();
    assert!(!joints.second_wake(JOINT, 1), "never judged");
    run_bearing(&mut joints, 1..=81, |_| steady_bearing(), |_| 0.0, false);
    assert!(joints.second_wake(JOINT, 81));
    assert!(
        !joints.second_wake(JOINT, 82),
        "the first wake of tick 82 not judged yet"
    );
    assert!(!joints.second_wake(JOINT + 8, 81));
    run_bearing(&mut joints, 82..=82, |_| steady_bearing(), |_| 1.0, false);
    assert!(!joints.second_wake(JOINT, 82), "it moved");
    assert_eq!(joints.len(), 1);
}

// The window holds one sample per tick: a second judgement in the same tick (a second vf27 call) adds none, as in the
// standalone hold, though it moves the unwrapped angle the next sample starts from.
#[test]
fn a_second_judgement_in_one_tick_adds_no_sample() {
    let mut joints = Joints::default();
    run_bearing(&mut joints, 1..=100, |_| steady_bearing(), |_| 0.0, false);
    let again = joints.judge(JOINT, Kind::Bearing, 100, &steady_bearing(), 0.05, false);
    assert!(again.holding, "judged on the samples so far");
    let next = run_bearing(&mut joints, 101..=101, |_| steady_bearing(), |_| 0.0, false);
    assert!(next[0].holding, "0.05 never entered the window");
}

#[test]
fn a_piston_stalled_short_of_its_target_holds_and_one_closing_in_does_not() {
    let mut stalled = Joints::default();
    let judged = run_piston(
        &mut stalled,
        1..=150,
        |_| piston(1000.0, 5.0),
        |tick| 4.0 + if tick.is_multiple_of(2) { 0.004 } else { 0.0 },
    );
    assert_eq!(first_holding(&judged, 1), Some(1 + WINDOW_TICKS));
    assert!(judged[80..].iter().all(|j| j.holding));

    let mut closing = Joints::default();
    let judged = run_piston(
        &mut closing,
        1..=150,
        |_| piston(1000.0, 5.0),
        |tick| f64::from(tick) * 0.03,
    );
    assert_eq!(first_holding(&judged, 1), None);
}

// A record needs d: a piston edging in by less than d per quarter still holds.
#[test]
fn a_piston_edging_in_by_less_than_d_a_quarter_holds_and_one_edging_faster_does_not() {
    let quarter = f64::from(QUARTER_TICKS);
    for (per_quarter, holds) in [(0.5 * D, true), (1.5 * D, false)] {
        let mut joints = Joints::default();
        let judged = run_piston(
            &mut joints,
            1..=150,
            |_| piston(1000.0, 5.0),
            |tick| 4.0 + per_quarter * f64::from(tick) / quarter,
        );
        assert_eq!(judged[149].holding, holds, "{per_quarter} a quarter");
    }
}

#[test]
fn a_piston_record_counts_only_from_its_command_epoch() {
    // A target step of more than d is held off by the target's spread for a whole window, longer than the epoch's
    // quarter, so the epoch matters only where the target creeps: 0.4 d per window away from the piston standing at
    // 4.0. Once it is d from where the epoch began, a new epoch starts, with no record to compare against for a
    // quarter.
    let creep = |tick: u32| 5.0 + 0.4 * D as f32 * tick as f32 / WINDOW_TICKS as f32;
    let reset = (2..)
        .find(|&tick| f64::from(creep(tick)) - f64::from(creep(1)) > D)
        .expect("the target creeps past d");
    let mut moved = Joints::default();
    let last = reset + 2 * QUARTER_TICKS;
    let judged = run_piston(
        &mut moved,
        1..=last,
        |tick| piston(1000.0, creep(tick)),
        |_| 4.0,
    );
    let holding = |tick: u32| judged[tick as usize - 1].holding;
    assert!((1 + WINDOW_TICKS..reset).all(holding));
    assert!(!(reset..reset + QUARTER_TICKS).any(holding));
    assert!((reset + QUARTER_TICKS..=last).all(holding));

    // A target nudged by less than d keeps the epoch.
    let mut nudged = Joints::default();
    let target = |tick| {
        piston(
            1000.0,
            if tick < 100 {
                5.0
            } else {
                5.0 + 0.5 * D as f32
            },
        )
    };
    let judged = run_piston(&mut nudged, 1..=200, target, |_| 4.0);
    assert!(judged[80..].iter().all(|j| j.holding));
}

#[test]
fn a_force_change_starts_a_new_epoch_and_a_new_window() {
    let mut joints = Joints::default();
    let force = |tick| piston(if tick < 100 { 1000.0 } else { 2000.0 }, 5.0);
    let judged = run_piston(&mut joints, 1..=250, force, |_| 4.0);
    assert!(judged[98].holding);
    assert_eq!(first_holding(&judged[99..], 100), Some(100 + WINDOW_TICKS));
}

#[test]
fn a_nan_angle_keeps_its_joint_from_holding_for_the_rest_of_the_world() {
    let mut joints = Joints::default();
    let angle = |tick| if tick == 90 { f64::NAN } else { 0.0 };
    let judged = run_bearing(&mut joints, 1..=400, |_| steady_bearing(), angle, false);
    assert!(judged[88].holding);
    // The unwrapped angle stays NaN from tick 90 on (NaN + step), so every later sample is NaN too.
    assert!(judged[89..].iter().all(|j| !j.holding));
}

// The spread forgets a NaN once a number follows it (a command field's NaN), while the closest approach stays NaN.
// Both are kept on purpose so the decisions stay those of the standalone hold (`extremes`' tests hold the spread to
// its fold).
#[test]
fn a_nan_target_blocks_the_hold_only_while_it_is_the_newest_sample_as_the_standalone_hold_did() {
    let mut joints = Joints::default();
    let command = |tick| bearing(0.0, 5.0, 1, if tick == 100 { f64::NAN } else { 0.0 });
    let judged = run_bearing(&mut joints, 1..=120, command, |_| 0.0, false);
    assert!(judged[98].holding, "tick 99");
    assert!(!judged[99].holding, "tick 100: the newest target is NaN");
    assert!(
        judged[100..].iter().all(|j| j.holding),
        "from tick 101 the target's spread restarts after the NaN"
    );
}

#[test]
fn the_record_tests_closest_approach_stays_nan_after_a_nan_as_the_standalone_hold_did() {
    let samples: VecDeque<Sample> = [0.5, f64::NAN, 0.0, 0.001]
        .into_iter()
        .enumerate()
        .map(|(tick, coord)| Sample {
            tick: tick as u32,
            coord,
            target: 0.0,
        })
        .collect();
    assert!(closest(&samples, |_| true).is_nan());
}

#[test]
fn a_nan_piston_length_keeps_its_joint_from_holding_for_the_rest_of_the_world() {
    let mut joints = Joints::default();
    let length = |tick| if tick == 120 { f64::NAN } else { 4.0 };
    let judged = run_piston(&mut joints, 1..=400, |_| piston(1000.0, 5.0), length);
    assert!(judged[118].holding);
    assert!(judged[119..].iter().all(|j| !j.holding));
}

// A piston that reached its target and stands there is not judged, so its history has a pause. Then the player removes
// it, and the game puts a new piston with the same settings at its address, far from the target and moving slowly.
#[test]
fn a_new_piston_at_a_freed_pistons_address_starts_over_and_the_same_one_after_a_pause_does_not() {
    let judge = |joints: &mut Joints, id, tick, length| {
        let command = piston(1000.0, 5.0);
        joints.judge(JOINT, Kind::Piston { id }, tick, &command, length, false)
    };
    let arrived = || {
        let mut joints = Joints::default();
        for tick in 1..=200 {
            judge(&mut joints, 7, tick, 4.9);
        }
        joints
    };

    assert!(judge(&mut arrived(), 7, 1000, 4.9).holding);

    let mut joints = arrived();
    for tick in 1000..=1400 {
        let length = 1.0 + f64::from(tick - 1000) * 0.002;
        assert!(!judge(&mut joints, 8, tick, length).holding, "tick {tick}");
    }
    assert_eq!(joints.len(), 1);

    let mut joints = arrived();
    assert!(
        !judge(&mut joints, 8, 201, 4.9).covered,
        "no pause between the two"
    );
}

#[test]
fn a_bearing_at_a_freed_pistons_address_starts_over() {
    let mut joints = Joints::default();
    run_piston(&mut joints, 1..=100, |_| piston(1000.0, 5.0), |_| 0.3);
    let judged = run_bearing(
        &mut joints,
        301..=400,
        |_| bearing(1.0, 1000.0, 0, 5.0),
        |_| 0.3,
        false,
    );
    assert_eq!(first_holding(&judged, 301), Some(301 + WINDOW_TICKS));
}

#[test]
fn a_piston_at_a_freed_bearings_address_starts_over() {
    let mut joints = Joints::default();
    run_bearing(
        &mut joints,
        1..=100,
        |_| bearing(1.0, 1000.0, 0, 5.0),
        |_| 4.9,
        false,
    );
    let judged = run_piston(&mut joints, 101..=200, |_| piston(1000.0, 5.0), |_| 4.9);
    assert_eq!(first_holding(&judged, 101), Some(101 + WINDOW_TICKS));
}

// The game restarts its tick at a world load, and a joint of the new world may take an old joint's address.
#[test]
fn a_world_load_starts_every_joint_over() {
    let mut joints = Joints::default();
    joints.judge(JOINT + 8, PISTON, 5000, &piston(1000.0, 5.0), 4.0, false);
    let old_world = run_bearing(
        &mut joints,
        5000..=5100,
        |_| steady_bearing(),
        |_| 0.0,
        false,
    );
    assert!(old_world[100].holding);
    assert_eq!(joints.len(), 2);

    let new_world = run_bearing(&mut joints, 1..=100, |_| steady_bearing(), |_| 2.0, false);
    assert_eq!((joints.len(), joints.worlds_left()), (1, 1));
    assert_eq!(first_holding(&new_world, 1), Some(1 + WINDOW_TICKS));
    assert!(
        !joints.second_wake(JOINT, 5100),
        "the old world's decision is gone"
    );
}

// A tick that goes back by a window or less is not a world load: the history stays.
#[test]
fn a_tick_a_little_behind_keeps_every_joint() {
    let mut joints = Joints::default();
    joints.judge(JOINT + 8, PISTON, 1, &piston(1000.0, 5.0), 4.0, false);
    run_bearing(&mut joints, 1..=200, |_| steady_bearing(), |_| 0.0, false);
    run_bearing(&mut joints, 120..=120, |_| steady_bearing(), |_| 0.0, false);
    assert_eq!((joints.len(), joints.worlds_left()), (2, 0));
    let later = run_bearing(&mut joints, 201..=201, |_| steady_bearing(), |_| 0.0, false);
    assert!(later[0].holding);
}

#[test]
fn commands_keep_the_strength_bits_and_widen_the_rest() {
    let bearing = Command::from(&BearingMotor {
        speed: 0.5,
        impulse: [1, 2, 3, 4],
        angle_mode: 9,
        target: 1.25,
    });
    assert_eq!(
        bearing,
        Command {
            strength: [1, 2, 3, 4, 9],
            speed: 0.5,
            target: 1.25
        }
    );
    let piston = Command::from(&PistonMotor {
        force: [5, 6, 7, 8],
        target: 2.5,
        speed: 0.25,
        length: 9.0,
        id: 7,
    });
    assert_eq!(
        piston,
        Command {
            strength: [5, 6, 7, 8, 0],
            speed: 0.25,
            target: 2.5
        }
    );
}

// The replay gate: every piston judgement recorded from the standalone hold running rule v4 (`pistons.bin` traces),
// fed to this rule in order, gives the same decision. RETROFIT_PISTON_TRACES lists the trace files, separated as PATH
// is.
//
// A record is 24 bytes, little-endian: tick u32, piston id u16 (in order of first judgement), flags u8 (bit 0 holding,
// bit 1 covered), a zero byte, then force, target and speed as the joint holds them (f32 bits) and the raw length f32.
#[test]
#[ignore = "needs recorded piston traces: set RETROFIT_PISTON_TRACES"]
fn recorded_piston_traces_replay_to_the_same_decisions() {
    const RECORD: usize = 24;
    let traces = std::env::var_os("RETROFIT_PISTON_TRACES")
        .expect("RETROFIT_PISTON_TRACES lists the traces");
    let paths: Vec<PathBuf> = std::env::split_paths(&traces).collect();
    assert!(!paths.is_empty());
    let (mut judged, mut holding) = (0usize, 0usize);
    for path in &paths {
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let (records, rest) = bytes.as_chunks::<RECORD>();
        assert!(rest.is_empty(), "{}", path.display());
        let mut joints = Joints::default();
        for (index, record) in records.iter().enumerate() {
            let f32_at =
                |at: usize| f32::from_le_bytes(record[at..at + 4].try_into().expect("4 bytes"));
            let tick = u32::from_le_bytes(record[..4].try_into().expect("4 bytes"));
            let id = usize::from(u16::from_le_bytes([record[4], record[5]]));
            let motor = PistonMotor {
                force: record[8..12].try_into().expect("4 bytes"),
                target: f32_at(12),
                speed: f32_at(16),
                length: f32_at(20),
                id: id as u32,
            };
            let judgement = joints.judge(
                id,
                Kind::Piston { id: id as u32 },
                tick,
                &Command::from(&motor),
                f64::from(motor.length),
                false,
            );
            let recorded = (record[6] & 1 != 0, record[6] & 2 != 0);
            assert_eq!(
                (judgement.holding, judgement.covered),
                recorded,
                "{} record {index}: tick {tick}, piston {id}",
                path.display()
            );
            judged += 1;
            holding += usize::from(recorded.0);
        }
    }
    eprintln!(
        "replayed {} traces: {judged} judgements, {holding} holding, all equal to the recorded ones",
        paths.len()
    );
}
