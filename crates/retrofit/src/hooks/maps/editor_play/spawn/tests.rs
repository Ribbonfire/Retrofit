use std::cell::{Cell, RefCell};
use std::ptr;

use super::*;
use crate::hooks::maps::editor_play::back::TEST_STATICS;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Value {
    Number(f64),
    Vec3(*mut [f32; 3]),
    /// A userdata of another type, such as the world or the player.
    Other,
    Metatable(&'static str),
}

thread_local! {
    /// The binding's arguments; the first is at index 1.
    static STACK: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
    static PASSED_ON: Cell<usize> = const { Cell::new(0) };
}

fn value(index: c_int) -> Option<Value> {
    STACK.with_borrow(|stack| {
        let at = if index < 0 {
            stack.len().checked_sub(index.unsigned_abs() as usize)?
        } else {
            index as usize - 1
        };
        stack.get(at).copied()
    })
}

fn push(value: Value) {
    STACK.with_borrow_mut(|stack| stack.push(value));
}

unsafe extern "C" fn kind(_: *mut LuaState, index: c_int) -> c_int {
    match value(index) {
        Some(Value::Number(_)) => LUA_TNUMBER,
        Some(Value::Vec3(_) | Value::Other) => LUA_TUSERDATA,
        _ => -1,
    }
}

unsafe extern "C" fn to_number(_: *mut LuaState, index: c_int) -> f64 {
    match value(index) {
        Some(Value::Number(number)) => number,
        other => unreachable!("{other:?} read as a number"),
    }
}

unsafe extern "C" fn push_number(_: *mut LuaState, number: f64) {
    push(Value::Number(number));
}

unsafe extern "C" fn replace(_: *mut LuaState, index: c_int) {
    STACK.with_borrow_mut(|stack| {
        let top = stack.pop().expect("a value to put");
        stack[index as usize - 1] = top;
    });
}

unsafe extern "C" fn to_userdata(_: *mut LuaState, index: c_int) -> *mut c_void {
    match value(index) {
        Some(Value::Vec3(floats)) => floats.cast(),
        other => unreachable!("{other:?} read as a Vec3"),
    }
}

unsafe extern "C" fn get_metatable(_: *mut LuaState, index: c_int) -> c_int {
    match value(index) {
        Some(Value::Vec3(_)) => push(Value::Metatable("Vec3")),
        Some(Value::Other) => push(Value::Metatable("World")),
        _ => return 0,
    }
    1
}

unsafe extern "C" fn get_field(_: *mut LuaState, index: c_int, name: *const c_char) {
    assert_eq!(index, LUA_REGISTRYINDEX);
    // SAFETY: the wrappers' own literal.
    assert_eq!(unsafe { CStr::from_ptr(name) }, c"Vec3");
    push(Value::Metatable("Vec3"));
}

unsafe extern "C" fn raw_equal(_: *mut LuaState, one: c_int, other: c_int) -> c_int {
    c_int::from(value(one) == value(other))
}

unsafe extern "C" fn set_top(_: *mut LuaState, index: c_int) {
    STACK.with_borrow_mut(|stack| {
        let len = if index < 0 {
            stack.len() + 1 - index.unsigned_abs() as usize
        } else {
            index as usize
        };
        stack.truncate(len);
    });
}

unsafe extern "C-unwind" fn games_binding(_: *mut LuaState) -> c_int {
    PASSED_ON.set(PASSED_ON.get() + 1);
    1
}

/// What `binding`, called with `arguments`, passes on to the game's function.
fn call(binding: BindingFn, arguments: &[Value]) -> Vec<Value> {
    STACK.set(arguments.to_vec());
    let before = PASSED_ON.get();
    // SAFETY: the fake Lua reads no state.
    assert_eq!(unsafe { binding(ptr::null_mut()) }, 1);
    assert_eq!(PASSED_ON.get(), before + 1, "the game's runs once");
    STACK.take()
}

fn ends(from: &mut [f32; 3], to: &mut [f32; 3]) -> [Value; 2] {
    [Value::Vec3(from), Value::Vec3(to)]
}

const THE_SPOT: Spot = Spot {
    x: -100.0,
    y: 200.0,
    yaw: 0.5,
};

// A single test, because the armed flags and the Lua API the wrappers use are process-wide.
#[test]
fn a_plays_three_calls_move_to_the_spot_once_and_every_other_call_passes_untouched() {
    use Value::{Number, Other, Vec3};

    let _statics = TEST_STATICS.lock().unwrap_or_else(PoisonError::into_inner);
    let fake = Lua {
        kind,
        to_number,
        push_number,
        replace,
        to_userdata,
        get_metatable,
        get_field,
        raw_equal,
        set_top,
    };
    assert!(LUA.set(fake).is_ok(), "no other test sets it");
    for original in [&LOAD, &CAST, &CREATE] {
        original.store(games_binding as *const () as usize, Ordering::SeqCst);
    }
    let first_cell = [Other, Number(0.0), Number(0.0), Other];

    arm(THE_SPOT);
    assert_eq!(call(load_cell, &first_cell), first_cell, "not installed");
    INSTALLED.store(true, Ordering::SeqCst);
    arm(THE_SPOT);

    let elsewhere = [Other, Number(0.0), Number(1.0), Other];
    assert_eq!(call(load_cell, &elsewhere), elsewhere);
    assert_eq!(
        call(load_cell, &first_cell),
        [Other, Number(-2.0), Number(3.0), Other],
        "the spot's cell"
    );
    assert_eq!(call(load_cell, &first_cell), first_cell, "once a Play");

    let (mut from, mut to) = ([16.0, 16.0, 50.0], [16.0, 16.0, -1024.0]);
    call(spherecast, &ends(&mut from, &mut to));
    assert_eq!((from, to), ([16.0, 16.0, 50.0], [16.0, 16.0, -1024.0]));
    call(spherecast, &[Other, Other]);
    for moved in [[-100.0, 200.0], [16.0, 16.0]] {
        // Moved the first time, left as the script's the second.
        let (mut from, mut to) = ([16.0, 16.0, 1024.0], [16.0, 16.0, -1024.0]);
        call(spherecast, &ends(&mut from, &mut to));
        let [x, y] = moved;
        assert_eq!((from, to), ([x, y, 1024.0], [x, y, -1024.0]));
    }

    // The hit's lerp is slightly off the spot; the script's yaw and pitch are replaced.
    let mut hit = [-100.004, 199.996, 12.5];
    let arguments = [Other, Other, Vec3(&mut hit), Number(9.0), Number(9.0)];
    assert_eq!(
        call(create_character, &arguments)[3..],
        [Number(0.5), Number(0.0)]
    );
    assert_eq!(hit, [-100.004, 199.996, 12.5]);
    assert_eq!(call(create_character, &arguments), arguments, "once a Play");

    // No ground under the spot: the script's fallback height, over the spot.
    arm(THE_SPOT);
    let mut missed = [16.0, 16.0, 100.0];
    let (arguments, lines) =
        log::capture::lines(|| call(create_character, &[Other, Other, Vec3(&mut missed)]));
    assert_eq!(arguments[3..], [Number(0.5), Number(0.0)]);
    assert_eq!(missed, [-100.0, 200.0, 100.0]);
    assert_eq!(
        lines,
        ["editor play: no ground under (-100, 200); the player starts 100 m up there"]
    );

    // A character created anywhere else is not the Play's.
    arm(THE_SPOT);
    let arguments = [Other, Other, Vec3(&mut [40.0, 200.0, 3.0])];
    assert_eq!(call(create_character, &arguments), arguments);

    arm(THE_SPOT);
    disarm();
    assert_eq!(call(load_cell, &first_cell), first_cell, "the game ended");
    INSTALLED.store(false, Ordering::SeqCst);
}
