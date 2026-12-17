//! The Tile Builder camera's far plane (`hooks::maps::far_plane`). The TileEditor builds its camera with the far plane
//! at 1500 m, so a tile reaching farther from the eye is visibly cut off in front of the camera, the same draw
//! distance problem as in the World Builder. Each Tile Builder frame the plane moves out to the tile's farthest corner
//! from the eye, and back to the game's value when the editor closes.

use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use crate::game::build::tile_editor::GAME_FAR_METRES;
use crate::game::build::{CELL_METRES, MOST_CELLS, tile, tile_editor, tile_editor_state};
use crate::hooks::maps::far_plane::{self, Plane};
use crate::{kill_switch, log};

/// Set once this code has panicked; the plane is left alone for the rest of the run.
static BROKEN: AtomicBool = AtomicBool::new(false);
static PLANE: Mutex<Plane> = Mutex::new(Plane::new(
    GAME_FAR_METRES,
    "tile builder: the camera",
    "the tile's far corner",
));

/// The far plane the camera at `eye` needs for a tile of `cells` (x, y), which the editor lays out from the origin
/// along +x and +y. Never nearer than the game's own plane.
pub fn needed(eye: [f32; 3], cells: [i32; 2]) -> f32 {
    let metres = |cells: i32| (cells * CELL_METRES) as f32;
    far_plane::reaching(
        eye,
        (0.0, metres(cells[0])),
        (0.0, metres(cells[1])),
        GAME_FAR_METRES,
    )
}

/// Runs one Tile Builder frame: moves the plane out for the open tile while the editor stays (`open`), and back to the
/// game's on the frame it closes or once the kill switch trips. A panic turns the feature off for the run and is
/// logged.
///
/// # Safety
/// `state` is the live TileEditorState the loop asked for its next state, on the loop's thread.
pub unsafe fn frame(state: *mut u8, open: bool) {
    if BROKEN.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: the caller's contract.
    let ran = panic::catch_unwind(AssertUnwindSafe(|| unsafe { move_plane(state, open) }));
    if ran.is_err() && !BROKEN.swap(true, Ordering::Relaxed) {
        log::line(
            "tile builder: the far plane is off for this run, Retrofit's code panicked; the camera sees as far as \
             the game's",
        );
    }
}

// # Safety
// As for `frame`.
unsafe fn move_plane(state: *mut u8, open: bool) {
    // SAFETY: the caller's contract; the state's load stores its TileEditor at this offset (`build::tile_builder`).
    let editor = unsafe { state.add(tile_editor_state::EDITOR).cast::<usize>().read() };
    if editor == 0 {
        return;
    }
    // SAFETY: the state's live TileEditor.
    let wanted = (open && !kill_switch::tripped())
        .then(|| unsafe { wanted(editor) })
        .flatten();
    let mut plane = PLANE.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: as above; the editor's constructor stores the far plane at this offset.
    unsafe { plane.settle(editor, (editor + tile_editor::FAR) as *mut f32, wanted) };
}

// The plane the editor's tile needs from its eye, or `None` if no tile is open or its sides are out of range.
//
// # Safety
// `editor` is a live TileEditor, on the loop's thread.
unsafe fn wanted(editor: usize) -> Option<f32> {
    // SAFETY: the caller's contract; the editor's set-tile function stores the tile there, null before one is open.
    let tile = unsafe { ((editor + tile_editor::TILE) as *const usize).read_unaligned() };
    if tile == 0 {
        return None;
    }
    // SAFETY: the editor's live tile, with its cells where the tile's constructor copies them, and the eye at the
    // offset read in the exe (`tile_editor::EYE`).
    let (cells, eye) = unsafe {
        (
            ((tile + tile::CELLS) as *const [i32; 2]).read_unaligned(),
            ((editor + tile_editor::EYE) as *const [f32; 3]).read_unaligned(),
        )
    };
    let sides = 1..=MOST_CELLS;
    (sides.contains(&cells[0]) && sides.contains(&cells[1])).then(|| needed(eye, cells))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_tile_keeps_the_games_plane() {
        // The game's XL tile, 8 x 8 cells or 512 m a side, from the eye position the editor opens it with.
        assert_eq!(needed([256.0, -300.0, 500.0], [8, 8]), GAME_FAR_METRES);
    }

    #[test]
    fn a_large_tile_reaches_its_far_corner_where_the_old_distance_cut_it() {
        // A 64 x 64 tile seen from (1648, 1648, 566) is cut off at 1500 m and whole at 6000 m in game.
        let plane = needed([1648.0, 1648.0, 566.0], [64, 64]);
        let corner = (4096.0_f32 - 1648.0).hypot(4096.0 - 1648.0).hypot(566.0);
        assert!(
            (plane - (corner + far_plane::MARGIN_METRES)).abs() < 1.0,
            "{plane}"
        );
        assert!(plane < 6000.0);
        // A rectangle: its long side counts, and from the origin the far corner is the diagonal.
        let plane = needed([0.0, 0.0, 0.0], [64, 4]);
        assert!((plane - (4096.0_f32.hypot(256.0) + far_plane::MARGIN_METRES)).abs() < 1.0);
    }

    #[test]
    fn the_frame_moves_the_plane_for_a_big_tile_and_puts_it_back_when_the_editor_closes() {
        let mut tile = vec![0u8; 0x118];
        tile[tile::CELLS..tile::CELLS + 8]
            .copy_from_slice(&[64i32.to_le_bytes(), 64i32.to_le_bytes()].concat());
        let mut editor = vec![0u8; 0x2b8];
        editor[tile_editor::TILE..tile_editor::TILE + 8]
            .copy_from_slice(&(tile.as_ptr() as usize).to_le_bytes());
        editor[tile_editor::FAR..tile_editor::FAR + 4]
            .copy_from_slice(&GAME_FAR_METRES.to_le_bytes());
        for (at, value) in [1648.0f32, 1648.0, 566.0].into_iter().enumerate() {
            let at = tile_editor::EYE + at * 4;
            editor[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        let mut state = vec![0u8; 0x290];
        state[tile_editor_state::EDITOR..tile_editor_state::EDITOR + 8]
            .copy_from_slice(&(editor.as_ptr() as usize).to_le_bytes());
        let far = |editor: &[u8]| {
            f32::from_le_bytes(
                editor[tile_editor::FAR..tile_editor::FAR + 4]
                    .try_into()
                    .unwrap(),
            )
        };
        let ((), lines) = log::capture::lines(|| {
            // SAFETY: the test's state, editor and tile, laid out as the game's.
            unsafe { frame(state.as_mut_ptr(), true) };
        });
        let wanted = needed([1648.0, 1648.0, 566.0], [64, 64]);
        assert_eq!(far(&editor), wanted);
        assert_eq!(
            lines,
            [format!(
                "tile builder: the camera sees {wanted:.0} m far, the tile's far corner (the game's 1500)"
            )]
        );
        // SAFETY: as above.
        unsafe { frame(state.as_mut_ptr(), false) };
        assert_eq!(
            far(&editor),
            GAME_FAR_METRES,
            "the game's plane back as the editor closes"
        );
    }
}
