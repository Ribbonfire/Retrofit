//! The Tile Builder. The game's loop calls its state's next-state slot every frame to ask which state comes next (0
//! to stay), so that slot serves as the Tile Builder's frame. One detour serves every feature that needs the frame:
//! SM RTX's picture switch (`smrtx_view`); the Tile Builder's own New Tile window, shown again after a refused Create
//! (`new_tile`), and camera far plane, moved out to the tile's farthest corner (`far`); and Play's start of a saved
//! tile (`editor_play::tile_frame`). Each one subscribes with `listen`; the first call swaps the slot.

mod far;
mod new_tile;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

pub use self::new_tile::{MOST_CELLS as MOST_TILE_CELLS, install as install_new_tile};
use crate::hooks::maps::editor_play;
use crate::patch::slot::{self, SwapError};

/// `u32 NextState(GameState*)`. "C-unwind": nothing in it throws, but it is called from the game's loop.
type NextFn = unsafe extern "C-unwind" fn(*mut u8) -> u32;

/// A feature that receives the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listener {
    SmRtx,
    TileBuilder,
    TilePlay,
}

/// The swapped slot, 0 before the first `listen`; the lock serializes concurrent listens.
static SWAPPED: Mutex<usize> = Mutex::new(0);
static GAME_NEXT: AtomicUsize = AtomicUsize::new(0);
static SMRTX: AtomicBool = AtomicBool::new(false);
static TILE_BUILDER: AtomicBool = AtomicBool::new(false);
static TILE_PLAY: AtomicBool = AtomicBool::new(false);

/// Subscribes `listener` to the Tile Builder's frames, pointing TileEditorState's next-state slot at the detour if no
/// listener has yet.
///
/// # Safety
/// `slot` is TileEditorState's next-state slot in the loaded exe and `game` the function discovery found there, and
/// the loop either does not call it yet or calls it on a single thread.
pub unsafe fn listen(slot: usize, game: usize, listener: Listener) -> Result<(), SwapError> {
    let mut swapped = SWAPPED.lock().unwrap_or_else(PoisonError::into_inner);
    if *swapped == 0 {
        GAME_NEXT.store(game, Ordering::SeqCst);
        let detour: NextFn = tile_editor_next;
        // SAFETY: the caller's contract; the detour has the slot's signature.
        unsafe { slot::swap(slot as *mut usize, game, detour as usize) }?;
        *swapped = slot;
    } else if *swapped != slot || GAME_NEXT.load(Ordering::SeqCst) != game {
        // Discovery yields one slot; a second would be a Retrofit bug, and is left alone.
        return Err(SwapError::Foreign(*swapped));
    }
    match listener {
        Listener::SmRtx => SMRTX.store(true, Ordering::SeqCst),
        Listener::TileBuilder => TILE_BUILDER.store(true, Ordering::SeqCst),
        Listener::TilePlay => TILE_PLAY.store(true, Ordering::SeqCst),
    }
    Ok(())
}

// # Safety
// Called by the game's loop through TileEditorState's vtable, with that state.
unsafe extern "C-unwind" fn tile_editor_next(state: *mut u8) -> u32 {
    // SAFETY: the game's function, stored before the slot was swapped for this detour.
    let game_next =
        unsafe { std::mem::transmute::<usize, NextFn>(GAME_NEXT.load(Ordering::SeqCst)) };
    // SAFETY: the caller's contract.
    let mut next = unsafe { game_next(state) };
    // Play goes first: a game it starts closes the editor this frame, and the others must see that.
    if TILE_PLAY.load(Ordering::Relaxed) {
        // SAFETY: the state the loop asked, on the loop's thread; asked again the way the loop asks it.
        next = unsafe { editor_play::tile_frame(state, next, || game_next(state)) };
    }
    let open = next == 0;
    // SM RTX goes before the New Tile window, whose MyGUI show below may throw.
    if SMRTX.load(Ordering::Relaxed) {
        crate::hooks::maps::smrtx_view::editor_frame(open);
    }
    if TILE_BUILDER.load(Ordering::Relaxed) {
        // SAFETY: the state the loop asked, which keeps its TileEditor for its whole life, on the loop's thread.
        unsafe { far::frame(state, open) };
        // SAFETY: the state the loop asked, on the loop's thread, outside a click.
        unsafe { new_tile::frame(state) };
    }
    next
}

#[cfg(test)]
mod tests;
