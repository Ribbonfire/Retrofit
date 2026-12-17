//! Detours on two states' next-state slots. Every frame the loop asks the current state which state comes next, 0 to
//! stay. The World Builder's answer is where a requested Play turns into a game. PlayState's answer is where the
//! game's Exit, which asks for the menu, is redirected once to the editor Play started the game from: the World
//! Builder or the Tile Builder (`tile`).

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use super::back::{self, Back};
use super::spawn::{self, Spot};
use super::{culling, guarded, start};
use crate::game::build::editor_play::state;
use crate::hooks::maps::smrtx_view;
use crate::log;
use crate::patch::slot::{self, SwapError};

/// `u32 NextState(GameState*)`. "C-unwind": nothing in it throws, but it is called from the game's loop.
type NextFn = unsafe extern "C-unwind" fn(*mut u8) -> u32;

static WORLD_BUILDER_NEXT: AtomicUsize = AtomicUsize::new(0);
static PLAY_STATE_NEXT: AtomicUsize = AtomicUsize::new(0);
/// The editor state a game started by Play returns to; set when the game starts, cleared when it ends, 0 for none.
static RETURN_TO: AtomicU32 = AtomicU32::new(0);

/// Makes the game about to start return to the editor state `editor` (`state::WORLD_EDITOR` or
/// `state::TILE_EDITOR`) when the player leaves it; 0 for no way back.
fn return_to(editor: u32) {
    RETURN_TO.store(editor, Ordering::SeqCst);
}

/// Called while the main menu runs, so no game started by Play is in progress. One that ended before PlayState could
/// hand over must not leave its spawn and way back to the next game.
pub fn at_menu() {
    if RETURN_TO.swap(0, Ordering::SeqCst) != 0 {
        guarded((), || {
            spawn::disarm();
            back::forget();
        });
    }
}

/// Points PlayState's slot at `play_state_next` if it holds `game`.
///
/// # Safety
/// `slot` is PlayState's next-state slot in the loaded exe and `game` the function it holds.
pub unsafe fn swap_play_state(slot: usize, game: usize) -> Result<(), SwapError> {
    PLAY_STATE_NEXT.store(game, Ordering::SeqCst);
    let detour: NextFn = play_state_next;
    // SAFETY: the caller's contract; the detour has the slot's signature.
    unsafe { slot::swap(slot as *mut usize, game, detour as usize) }
}

/// Points the World Builder state's slot at `world_builder_next` if it holds `game`.
///
/// # Safety
/// As for `swap_play_state`, for the World Builder state.
pub unsafe fn swap_world_builder(slot: usize, game: usize) -> Result<(), SwapError> {
    WORLD_BUILDER_NEXT.store(game, Ordering::SeqCst);
    let detour: NextFn = world_builder_next;
    // SAFETY: as above.
    unsafe { slot::swap(slot as *mut usize, game, detour as usize) }
}

fn original(cell: &AtomicUsize) -> NextFn {
    // SAFETY: the game's function, stored before the slot was swapped for the detour that reads it.
    unsafe { std::mem::transmute::<usize, NextFn>(cell.load(Ordering::SeqCst)) }
}

// # Safety
// Called by the game's loop through the World Builder state's vtable, with that state.
unsafe extern "C-unwind" fn world_builder_next(world_builder: *mut u8) -> u32 {
    // SAFETY: the caller's contract.
    let next = unsafe { next_with_play(world_builder) };
    smrtx_view::editor_frame(next == 0);
    next
}

// The game's answer, or the game state when a requested Play starts.
//
// # Safety
// As for `world_builder_next`.
unsafe fn next_with_play(world_builder: *mut u8) -> u32 {
    let game_next = original(&WORLD_BUILDER_NEXT);
    // SAFETY: the caller's contract.
    let next = unsafe { game_next(world_builder) };
    if next != 0 {
        guarded((), start::drop_pending);
        return next;
    }
    // SAFETY: between the editor's updates, on the loop's thread.
    unsafe { back::settle() };
    // SAFETY: the state the loop is asking, on the loop's thread between frames, as when the Creative menu's Create
    // fills it.
    let Some((spot, editor_before)) = (unsafe { start::begin(world_builder) }) else {
        return next;
    };
    // SAFETY: as above; `begin` has just asked for the game.
    let again = start_game(state::WORLD_EDITOR, spot, editor_before, || unsafe {
        game_next(world_builder)
    });
    if again != state::GAME {
        log::line(&format!(
            "editor play: the World Builder answered {again}, not the game; Play starts nothing"
        ));
    }
    again
}

/// Asks the editor state `editor` again after a Play has requested the game, and returns the answer for the loop.
/// Only if the game actually starts does it get the way back to the editor, the player at `spot` and `back` for its
/// end: a spawn armed, or a way back set, for any other answer would be picked up by the next game from the menu.
pub fn start_game(editor: u32, spot: Spot, back: Back, ask_again: impl FnOnce() -> u32) -> u32 {
    let next = ask_again();
    if next == state::GAME {
        return_to(editor);
        guarded((), || {
            spawn::arm(spot);
            back::keep(back);
        });
    }
    next
}

// # Safety
// Called by the game's loop through PlayState's vtable, with that state.
unsafe extern "C-unwind" fn play_state_next(play: *mut u8) -> u32 {
    // SAFETY: the caller's contract.
    let next = unsafe { original(&PLAY_STATE_NEXT)(play) };
    if next == 0 {
        return next;
    }
    guarded((), spawn::disarm);
    let editor = RETURN_TO.swap(0, Ordering::SeqCst);
    if editor != 0 && next == state::MENU {
        let line = if editor == state::TILE_EDITOR {
            "tile play: the game ends; back to the Tile Builder"
        } else {
            "editor play: the game ends; back to the world editor"
        };
        log::line(line);
        // SAFETY: on the loop's thread, as PlayState hands over.
        unsafe { culling::let_go() };
        guarded((), back::returning);
        return editor;
    }
    guarded((), back::forget);
    next
}

#[cfg(test)]
mod tests;
