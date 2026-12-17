use std::sync::Mutex;

use super::*;

/// Calls recorded by `run`'s test, in order, with the menu and seconds each one got.
static CALLS: Mutex<Vec<(&str, usize, f32)>> = Mutex::new(Vec::new());

fn called(who: &'static str, menu: *mut c_void, dt: f32) {
    CALLS
        .lock()
        .expect("unpoisoned")
        .push((who, menu as usize, dt));
}

unsafe extern "C-unwind" fn game_update(menu: *mut c_void, dt: f32) {
    called("game", menu, dt);
}

unsafe fn popup_follows(menu: *mut c_void, dt: f32) {
    called("popup", menu, dt);
}

unsafe fn line_follows(menu: *mut c_void, dt: f32) {
    called("line", menu, dt);
}

// The only test that runs the fakes above, so CALLS is not shared.
#[test]
fn the_games_update_runs_first_then_each_follower_in_order_with_its_menu_and_seconds() {
    let menu = 0x1000 as *mut c_void;
    // SAFETY: fakes that only record their calls.
    unsafe { run(game_update, &[popup_follows, line_follows], menu, 0.25) };
    assert_eq!(
        *CALLS.lock().expect("unpoisoned"),
        [
            ("game", 0x1000, 0.25),
            ("popup", 0x1000, 0.25),
            ("line", 0x1000, 0.25)
        ]
    );
}

#[test]
fn each_of_ours_follows_the_games_update_in_its_place() {
    let popup: FollowFn = popup::after_update;
    let line: FollowFn = menu_line::after_update;
    let mods: FollowFn = mods_menu::after_update;
    let subscriptions: FollowFn = read_subscriptions;
    let play: FollowFn = end_editor_play;
    let trial: FollowFn = end_trial;
    let world: FollowFn = leave_world;
    assert_ne!(popup as usize, line as usize);
    assert_ne!(line as usize, mods as usize);
    assert_eq!(
        FOLLOWERS.map(|follow| follow as usize),
        [
            world as usize,
            popup as usize,
            line as usize,
            mods as usize,
            subscriptions as usize,
            play as usize,
            trial as usize
        ]
    );
}

// Different bodies, so the compiler cannot fold the two into one address.
unsafe extern "C-unwind" fn unreached(_menu: *mut c_void, _dt: f32) {
    unreachable!("the tests below only swap slots: the game's");
}

unsafe extern "C-unwind" fn unreached_detour(_menu: *mut c_void, _dt: f32) {
    unreachable!("the tests below only swap slots: the detour");
}

#[test]
fn the_first_install_swaps_the_slot_and_keeps_the_games_update_and_a_later_one_leaves_it() {
    let shared = SharedSlot::new();
    let game: UpdateFn = unreached;
    let detour: UpdateFn = unreached_detour;
    assert_ne!(game as usize, detour as usize);
    let mut slot = Box::new(game as usize);
    let cell = &raw mut *slot as usize;
    // SAFETY: a live heap cell holding `game` until the swap.
    let swap = || unsafe { shared.swap_once(cell, game as usize, detour, swap_slot) };
    assert_eq!(swap(), Ok(()));
    assert_eq!(*slot, detour as usize);
    assert_eq!(
        shared.original.get().map(|&kept| kept as usize),
        Some(game as usize)
    );
    // A real second swap would find the detour in the slot and fail; the first call's outcome is returned instead.
    assert_eq!(swap(), Ok(()));
    assert_eq!(*slot, detour as usize);
}

/// The shared slot that `swap_seeing_the_games_update` inspects.
static KEPT_FIRST: SharedSlot = SharedSlot::new();

/// A swap that writes nothing and succeeds only if `KEPT_FIRST` already holds the game's update.
unsafe fn swap_seeing_the_games_update(
    _slot: *mut usize,
    expected: usize,
    _new: usize,
) -> Result<(), String> {
    match KEPT_FIRST.original.get() {
        Some(&kept) if kept as usize == expected => Ok(()),
        kept => Err(format!("the slot is swapped while it keeps {kept:?}")),
    }
}

// The detour can run as soon as the slot holds it, so the game's update it calls must be stored by then.
#[test]
fn the_games_update_is_kept_before_the_slot_is_swapped() {
    let game: UpdateFn = unreached;
    // SAFETY: the swap is a fake that writes nothing.
    let swapped = unsafe {
        KEPT_FIRST.swap_once(
            0x1000,
            game as usize,
            unreached_detour,
            swap_seeing_the_games_update,
        )
    };
    assert_eq!(swapped, Ok(()));
}

#[test]
fn a_slot_another_module_holds_is_left_as_it_is_and_every_install_gets_its_reason() {
    let shared = SharedSlot::new();
    let game: UpdateFn = unreached;
    let detour: UpdateFn = unreached_detour;
    let mut slot = Box::new(0x1234_usize);
    let cell = &raw mut *slot as usize;
    let refused = Err("the slot already holds 0x1234".to_owned());
    // SAFETY: a live heap cell; the swap compares before it writes.
    let swap = || unsafe { shared.swap_once(cell, game as usize, detour, swap_slot) };
    assert_eq!(swap(), refused);
    // Stored before the swap was tried, even though no detour will ever read it.
    assert_eq!(
        shared.original.get().map(|&kept| kept as usize),
        Some(game as usize)
    );
    *slot = game as usize;
    assert_eq!(swap(), refused, "tried once");
    assert_eq!(*slot, game as usize, "untouched");
}

#[test]
fn an_install_for_another_slot_or_update_is_refused_and_leaves_its_slot() {
    let shared = SharedSlot::new();
    let game: UpdateFn = unreached;
    let detour: UpdateFn = unreached_detour;
    let mut first = Box::new(game as usize);
    let mut second = Box::new(game as usize);
    let (first_cell, second_cell) = (&raw mut *first as usize, &raw mut *second as usize);
    // SAFETY: live heap cells holding `game`; the later swaps never write.
    let swap = |cell, original| unsafe { shared.swap_once(cell, original, detour, swap_slot) };
    assert_eq!(swap(first_cell, game as usize), Ok(()));
    let game = game as usize;
    assert_eq!(
        swap(second_cell, game),
        Err(format!(
            "taken at {first_cell:#x} from {game:#x} already, not at {second_cell:#x} from {game:#x}"
        ))
    );
    assert_eq!(*second, game, "untouched");
    assert!(swap(first_cell, game + 1).is_err(), "another update");
    assert_eq!(swap(first_cell, game), Ok(()), "the first one's");
}
