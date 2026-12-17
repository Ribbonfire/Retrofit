use super::*;

/// The state's own field, as the game's `mov eax, [rcx + 0x288]` reads it.
const NEXT: usize = 0x288;

unsafe extern "C-unwind" fn game_next(state: *mut u8) -> u32 {
    // SAFETY: the test's state, which holds the field.
    unsafe { state.add(NEXT).cast::<u32>().read_unaligned() }
}

// A single test, because the swapped slot is process-wide.
#[test]
fn the_slot_is_swapped_once_and_answers_what_the_games_function_does() {
    let game: NextFn = game_next;
    let mut slot = Box::new(game as usize);
    let at = std::ptr::from_mut(&mut *slot) as usize;
    // SAFETY: a heap cell holding the function, which the test calls only through the slot.
    unsafe { listen(at, game as usize, Listener::SmRtx) }
        .expect("the slot holds the game's function");
    let detour = *slot;
    assert_ne!(detour, game as usize, "the slot points at the detour");
    // SAFETY: as above.
    unsafe { listen(at, game as usize, Listener::SmRtx) }
        .expect("a second listener shares the detour");
    assert_eq!(*slot, detour, "not swapped twice");
    let mut other = Box::new(game as usize);
    // SAFETY: as above.
    let foreign = unsafe {
        listen(
            std::ptr::from_mut(&mut *other) as usize,
            game as usize,
            Listener::SmRtx,
        )
    };
    assert!(foreign.is_err(), "a second slot is left alone");
    assert_eq!(*other, game as usize);
    let mut state = vec![0u8; NEXT + 4];
    for answer in [0u32, 3] {
        state[NEXT..].copy_from_slice(&answer.to_le_bytes());
        // SAFETY: the slot's function has NextFn's signature; the state holds the field.
        let through = unsafe { std::mem::transmute::<usize, NextFn>(*slot)(state.as_mut_ptr()) };
        assert_eq!(through, answer, "0 stays in the editor, 3 the menu");
    }
}
