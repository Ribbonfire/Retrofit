//! The World Builder camera's far plane in a world that needs the window (`hooks::maps::far_plane`): far enough to
//! reach the farthest corner of the ground's window as seen from the eye.

use super::window::Bounds;
use crate::game::build::editor::GAME_FAR_METRES;
use crate::game::build::{CELL_METRES, REGION_METRES};
use crate::hooks::maps::far_plane;

/// The far plane the editor's camera at `eye` needs to see the window around `centre` (metres) with a reach of
/// `metres`, clipped to the world's `bounds`. Never nearer than the game's own plane.
pub fn needed(eye: [f32; 3], centre: (i32, i32), bounds: Bounds, metres: u32) -> f32 {
    // The ground's window is made of whole regions around the centre's region, so it reaches one region past the
    // distance.
    let half = (metres.div_ceil(REGION_METRES as u32) + 1) as f32 * REGION_METRES as f32;
    let span = |middle: i32, [least, past]: [i32; 2]| {
        let world = ((least * CELL_METRES) as f32, (past * CELL_METRES) as f32);
        let middle = middle as f32;
        ((middle - half).max(world.0), (middle + half).min(world.1))
    };
    far_plane::reaching(
        eye,
        span(centre.0, bounds.x),
        span(centre.1, bounds.y),
        GAME_FAR_METRES,
    )
}

#[cfg(test)]
mod tests;
