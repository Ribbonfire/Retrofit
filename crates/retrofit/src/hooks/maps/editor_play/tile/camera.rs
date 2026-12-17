//! The Tile Builder's camera across a Play, handled as in the World Builder: the player starts on the ground under
//! it, facing where it looks, and Exit puts it back where it was. The Tile Builder lays the tile out from its origin
//! along +x and +y, while the helper world lays it out from the cell `world::tile_corner` returns, so a position
//! shifts by that corner's offset in metres between the two.

use super::world::tile_corner;
use crate::game::build::{CELL_METRES, tile_editor};
use crate::hooks::maps::editor_play::back::{self, Back, TileBack};

use crate::hooks::maps::editor_play::spawn::Spot;
use crate::log;

/// The camera's floats (`tile_editor::CAMERA`).
pub type Floats = [f32; tile_editor::CAMERA_FLOATS];

/// Where the player starts in the helper world for a tile of `cells`: under the eye, facing the camera's heading, and
/// inside the tile, never on the empty cells around it.
pub fn spot(camera: &Floats, cells: [i32; 2]) -> Spot {
    let [x, y, z] = vector(camera, tile_editor::CAMERA_EYE);
    let at = tile_editor::CAMERA_TURN;
    let turn = [camera[at], camera[at + 1], camera[at + 2], camera[at + 3]];
    // The camera looks along its -z. When it looks straight down, its heading is where the top of the picture points,
    // its +y.
    let ahead = rotate(turn, [0.0, 0.0, -1.0]);
    let [hx, hy, _] = if ahead[0].hypot(ahead[1]) > 0.01 {
        ahead
    } else {
        rotate(turn, [0.0, 1.0, 0.0])
    };
    let length = hx.hypot(hy).max(f32::MIN_POSITIVE);
    let corner = tile_corner(cells);
    let [shift_x, shift_y] = corner.map(|cell| (cell * CELL_METRES) as f32);
    let [left, bottom] = corner;
    Spot::under_camera(
        [x + shift_x, y + shift_y, z],
        [x + shift_x + hx / length, y + shift_y + hy / length],
        [left, left + cells[0], bottom, bottom + cells[1]],
    )
}

fn vector(camera: &Floats, at: usize) -> [f32; 3] {
    [camera[at], camera[at + 1], camera[at + 2]]
}

/// `v` rotated by the unit quaternion `turn` (x, y, z, w): v + 2w (q x v) + 2 q x (q x v).
fn rotate(turn: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [x, y, z, w] = turn;
    let q = [x, y, z];
    let first = cross(q, v);
    let second = cross(q, first);
    [0, 1, 2].map(|axis| v[axis] + 2.0 * (w * first[axis] + second[axis]))
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The current camera floats of the TileEditor `editor`.
///
/// # Safety
/// `editor` is the live TileEditor, read on the loop's thread.
pub unsafe fn read(editor: *mut u8) -> Floats {
    // SAFETY: the caller's contract; the camera's floats (`tile_editor::CAMERA`).
    unsafe {
        editor
            .add(tile_editor::CAMERA)
            .cast::<Floats>()
            .read_unaligned()
    }
}

/// Runs every Tile Builder frame with its TileEditor `editor`: once the played tile is open again, restores the
/// camera. `open` returns the path of the open tile and is only called while a way back is pending.
///
/// # Safety
/// `editor` is the live TileEditor, on the loop's thread between its updates.
pub unsafe fn settle(editor: *mut u8, open: impl FnOnce() -> Option<String>) {
    let put_back = |back: &TileBack| {
        if open().as_deref() != Some(back.tile.as_str()) {
            return false;
        }
        // SAFETY: the caller's contract; the editor draws from these floats on its next update.
        unsafe {
            editor
                .add(tile_editor::CAMERA)
                .cast::<Floats>()
                .write_unaligned(back.camera)
        };
        log::line(&format!(
            "tile play: back in the Tile Builder on {}, the camera where it was",
            back.tile
        ));
        true
    };
    let gave_up = |back: &TileBack| {
        log::line(&format!(
            "tile play: the Tile Builder did not open {} again within {}; the camera stays at its start",
            back.tile,
            back::open_within_text()
        ));
    };
    back::settle_with(Back::tile, put_back, gave_up);
}

#[cfg(test)]
mod tests;
