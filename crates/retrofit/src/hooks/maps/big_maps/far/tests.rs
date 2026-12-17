use super::*;
use crate::hooks::maps::far_plane::{MARGIN_METRES, MOST_METRES};

// A 256 x 256 world around the origin: -128..128 cells, -8192..8192 m.
const WORLD: Bounds = Bounds {
    x: [-128, 128],
    y: [-128, 128],
};

#[test]
fn a_camera_over_the_middle_reaches_the_windows_far_corner() {
    // 4000 m is 6 regions out, so the half side is 7 * 736 = 5152 m; the corner is 5152 * sqrt 2 away, 100 m up.
    let plane = needed([0.0, 0.0, 100.0], (0, 0), WORLD, 4000);
    let corner = 5152.0_f32.hypot(5152.0).hypot(100.0);
    assert!((plane - (corner + MARGIN_METRES)).abs() < 1.0, "{plane}");
}

#[test]
fn the_window_stops_at_the_worlds_edge() {
    // At the world's corner the half of the window outside the world does not count: 5152 m inward each way.
    let at_corner = needed([8192.0, 8192.0, 0.0], (8192, 8192), WORLD, 4000);
    let inward = 5152.0_f32.hypot(5152.0) + MARGIN_METRES;
    assert!((at_corner - inward).abs() < 1.0, "{at_corner}");
}

#[test]
fn the_whole_largest_world_stays_under_the_most() {
    let plane = needed([-8192.0, -8192.0, 2000.0], (-8192, -8192), WORLD, 16384);
    assert!(plane > 23_000.0 && plane <= MOST_METRES, "{plane}");
}

#[test]
fn never_nearer_than_the_games_plane_and_a_lost_eye_keeps_it() {
    let small = Bounds {
        x: [0, 66],
        y: [0, 2],
    };
    assert_eq!(
        needed([0.0, 0.0, 0.0], (0, 0), small, 1000),
        GAME_FAR_METRES
    );
    assert_eq!(
        needed([f32::NAN, 0.0, 0.0], (0, 0), WORLD, 4000),
        GAME_FAR_METRES
    );
    // An eye at infinity counts as lost too: the game's plane, not the maximum.
    assert_eq!(
        needed([f32::INFINITY, 0.0, 0.0], (0, 0), WORLD, 4000),
        GAME_FAR_METRES
    );
}
