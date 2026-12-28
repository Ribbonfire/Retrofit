use std::ptr;

use super::*;
use crate::game::bullet::question::tests::leaving_out;

const TABLE: usize = 0x1000;
const LEFT_OUT: usize = 0x20;
const COUNTS: usize = 0x50;

/// Stands in for the game's function: every pair touches, ignored or not.
unsafe extern "C-unwind" fn touches(
    _: *mut c_void,
    _: *const c_void,
    _: *const c_void,
    callback: *mut AnyContact,
) {
    // SAFETY: the callback of these tests.
    unsafe { (*callback).touched = true };
}

const GAME: Game = Game {
    pair: touches,
    callback_table: TABLE,
};

/// Stands in for the game's function as it really behaves: a touch with an ignored object is not noted.
unsafe extern "C-unwind" fn touches_what_counts(
    _: *mut c_void,
    asked: *const c_void,
    met: *const c_void,
    callback: *mut AnyContact,
) {
    // SAFETY: the callback of these tests and its set.
    unsafe {
        if !(*callback).leaves_out(asked) && !(*callback).leaves_out(met) {
            (*callback).touched = true;
        }
    }
}

/// Tests a pair with a callback of this vtable. Returns whether a touch was noted, and the counters: met, left out,
/// equal, differed.
fn pair(table: usize, mode: LeverMode, asked: usize, met: usize) -> (bool, [u64; 4]) {
    pair_by(&GAME, table, mode, asked, met)
}

fn pair_by(
    game: &Game,
    table: usize,
    mode: LeverMode,
    asked: usize,
    met: usize,
) -> (bool, [u64; 4]) {
    let (mut callback, _nodes) = leaving_out(table, [0x10, LEFT_OUT, 0x30]);
    let counters = IgnoredTouchCounters::new();
    let arguments = (
        ptr::null_mut(),
        ptr::without_provenance(asked),
        ptr::without_provenance(met),
        &raw mut callback,
    );
    // SAFETY: the callback and its set are live, and the tests' version of the game's function reads nothing else.
    unsafe { work_out(game, mode, &counters, arguments) };
    let counted = [
        &counters.met,
        &counters.left_out,
        &counters.equal,
        &counters.differed,
    ]
    .map(|counter| counter.get());
    (callback.touched, counted)
}

#[test]
fn a_pair_with_a_thing_that_is_left_out_is_not_worked_out() {
    for (asked, met) in [(COUNTS, LEFT_OUT), (LEFT_OUT, COUNTS), (LEFT_OUT, LEFT_OUT)] {
        assert_eq!(
            pair(TABLE, LeverMode::On, asked, met),
            (false, [1, 1, 0, 0])
        );
    }
    assert_eq!(
        pair(TABLE, LeverMode::On, COUNTS, COUNTS + 8),
        (true, [1, 0, 0, 0])
    );
}

#[test]
fn another_callback_and_the_lever_off_leave_the_pair_to_the_game() {
    assert_eq!(
        pair(TABLE + 8, LeverMode::On, COUNTS, LEFT_OUT),
        (true, [0; 4])
    );
    assert_eq!(
        pair(TABLE, LeverMode::Off, COUNTS, LEFT_OUT),
        (true, [0; 4])
    );
}

#[test]
fn check_mode_works_the_pair_out_and_counts_an_answer_that_changes() {
    // `touches` does what the game never does: it notes a touch with an ignored object.
    assert_eq!(
        pair(TABLE, LeverMode::Check, COUNTS, LEFT_OUT),
        (true, [1, 1, 0, 1])
    );
    let game = Game {
        pair: touches_what_counts,
        ..GAME
    };
    assert_eq!(
        pair_by(&game, TABLE, LeverMode::Check, COUNTS, LEFT_OUT),
        (false, [1, 1, 1, 0])
    );
}
