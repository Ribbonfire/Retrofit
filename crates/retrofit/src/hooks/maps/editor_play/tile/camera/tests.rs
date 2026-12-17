use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
use std::time::Duration;

use super::{Floats, spot};
use crate::game::build::tile_editor::{CAMERA_EYE, CAMERA_TURN};
use crate::hooks::maps::editor_play::back::{self, Back, TEST_STATICS, TileBack};

/// The rotation that points the camera's -z along `ahead`.
fn looking(ahead: [f32; 3]) -> [f32; 4] {
    let length = (ahead[0] * ahead[0] + ahead[1] * ahead[1] + ahead[2] * ahead[2]).sqrt();
    let [x, y, z] = ahead.map(|axis| axis / length);
    // The shortest rotation from (0, 0, -1) to (x, y, z): (from x to, 1 + from . to), normalised.
    let turn = [y, -x, 0.0, 1.0 - z];
    let norm = turn.iter().map(|part| part * part).sum::<f32>().sqrt();
    turn.map(|part| part / norm)
}

fn camera(turn: [f32; 4], eye: [f32; 3]) -> Floats {
    let mut camera = [0.0; 14];
    camera[CAMERA_TURN..CAMERA_TURN + 4].copy_from_slice(&turn);
    camera[CAMERA_EYE..CAMERA_EYE + 3].copy_from_slice(&eye);
    camera
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn the_eye_moves_by_the_tiles_corner_in_the_service_world() {
    // A 20 x 5 tile starts at the world's cell (-10, -2), so its origin is at (-640, -128) in the world.
    let down = camera([0.0, 0.0, 0.0, 1.0], [100.0, 50.0, 300.0]);
    let at = spot(&down, [20, 5]);
    assert!(near(at.x, -540.0) && near(at.y, -78.0), "{at:?}");
    // A 1 x 1 tile sits on the world's cell (0, 0): no offset.
    let at = spot(&camera([0.0, 0.0, 0.0, 1.0], [32.0, 20.0, 50.0]), [1, 1]);
    assert!(near(at.x, 32.0) && near(at.y, 20.0), "{at:?}");
}

#[test]
fn the_player_faces_where_the_camera_looks() {
    let east = spot(
        &camera(looking([1.0, 0.0, -1.0]), [10.0, 10.0, 20.0]),
        [1, 1],
    );
    assert!(near(east.yaw, -FRAC_PI_2), "{east:?}");
    let north = spot(
        &camera(looking([0.0, 3.0, -1.0]), [10.0, 10.0, 20.0]),
        [1, 1],
    );
    assert!(near(north.yaw, 0.0), "{north:?}");
    let north_east = spot(
        &camera(looking([2.0, 2.0, -0.5]), [10.0, 10.0, 20.0]),
        [1, 1],
    );
    assert!(near(north_east.yaw, -FRAC_PI_4), "{north_east:?}");
}

#[test]
fn a_camera_looking_straight_down_heads_where_the_top_of_its_picture_points() {
    // No rotation: -z points down, the top of the picture +y, north.
    let plain = spot(&camera([0.0, 0.0, 0.0, 1.0], [10.0, 10.0, 20.0]), [1, 1]);
    assert!(near(plain.yaw, 0.0), "{plain:?}");
    // Rotated a quarter turn clockwise about z: the top points east.
    let half = -FRAC_PI_4;
    let turned = camera([0.0, 0.0, half.sin(), half.cos()], [10.0, 10.0, 20.0]);
    let east = spot(&turned, [1, 1]);
    assert!(near(east.yaw, -FRAC_PI_2), "{east:?}");
}

#[test]
fn the_opening_camera_of_a_big_tile_puts_the_player_two_metres_inside_its_corner() {
    // The Tile Builder opens a 64 x 64 tile with the camera at (-1448, -1448, 4944), looking at the tile's centre
    // (2048, 2048, 0).
    let opening = camera(
        looking([3496.0, 3496.0, -4944.0]),
        [-1448.0, -1448.0, 4944.0],
    );
    let at = spot(&opening, [64, 64]);
    assert!(near(at.x, -2046.0) && near(at.y, -2046.0), "{at:?}");
    assert!(near(at.yaw, -FRAC_PI_4), "{at:?}");
    // Beyond the far edge as well.
    let beyond = spot(
        &camera(looking([0.0, 1.0, -1.0]), [5000.0, 9000.0, 300.0]),
        [64, 64],
    );
    assert!(
        near(beyond.x, 2046.0) && near(beyond.y, 2046.0),
        "{beyond:?}"
    );
}

#[test]
fn a_rectangles_spot_stays_inside_its_own_width_and_height() {
    // Matches an in-game run: a 20 x 5 tile, the camera far out to the north-west looking straight down; the player
    // started at (-638, 190), two metres inside the tile's corner.
    let half = -FRAC_PI_4;
    let far = camera([0.0, 0.0, half.sin(), half.cos()], [-3000.0, 2000.0, 500.0]);
    let at = spot(&far, [20, 5]);
    assert!(near(at.x, -638.0) && near(at.y, 190.0), "{at:?}");
    let tall = spot(&far, [5, 20]);
    assert!(near(tall.x, -126.0) && near(tall.y, 638.0), "{tall:?}");
}

#[test]
fn each_editor_settles_only_its_own_way_back() {
    let _statics = TEST_STATICS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let tile = TileBack {
        tile: "$CONTENT_x/a.tile".to_owned(),
        camera: [1.0; 14],
    };
    back::keep(Back::Tile(tile.clone()));
    back::returning();
    let mut world_tried = false;
    back::settle_with(
        Back::world,
        |_| {
            world_tried = true;
            true
        },
        |_| (),
    );
    assert!(
        !world_tried,
        "the World Builder took the Tile Builder's way back"
    );
    // Not open yet: still waiting.
    back::settle_with(Back::tile, |_| false, |_| panic!("gave up at once"));
    let mut put = None;
    back::settle_with(
        Back::tile,
        |back| {
            put = Some(back.clone());
            true
        },
        |_| (),
    );
    assert_eq!(put.as_ref(), Some(&tile));
    // Done: nothing left to restore.
    back::settle_with(Back::tile, |_| panic!("put back twice"), |_| ());

    // Two minutes later, a new visit to the Tile Builder with the same tile open keeps its own camera, not the old one.
    back::keep(Back::Tile(tile.clone()));
    back::returning();
    back::backdate(Duration::from_secs(121));
    let mut gave_up = false;
    back::settle_with(
        Back::tile,
        |_| panic!("put back past the wait"),
        |_| gave_up = true,
    );
    assert!(gave_up);
    back::settle_with(Back::tile, |_| panic!("still waited for"), |_| ());
    back::forget();
}
