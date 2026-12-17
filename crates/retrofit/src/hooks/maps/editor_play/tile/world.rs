//! The helper world a tile is played in, written the way the World Builder writes a world (version 2: cells with
//! their tile, offsets and rotation, and corners one wider on each axis).
//!
//! The world is square. The game's `terrain_custom.lua` fences and fades a World Builder world by its x bounds on both
//! axes, so a 40 x 10 world indexes rows it does not have and the player falls through missing ground. Its side is
//! the tile's longer side, and the tile is centred on the world's cell (0, 0), where the game places a new player; the
//! cells around it are empty.

use std::fmt::Write;

/// The world's JSON for the tile at `tile` (its path in the game's form) of `cells` (x, y), each at least 1.
pub fn text(tile: &str, cells: [i32; 2]) -> String {
    let [width, height] = cells;
    let side = width.max(height);
    let low = -(side / 2);
    let [left, bottom] = tile_corner(cells);
    let tile = json_string(tile);
    let mut text = String::from("{\"cellData\":[");
    let mut first = true;
    for y in low..low + side {
        for x in low..low + side {
            let inside =
                (left..left + width).contains(&x) && (bottom..bottom + height).contains(&y);
            let (offset_x, offset_y, path) = if inside {
                (x - left, y - bottom, tile.as_str())
            } else {
                (0, 0, "\"\"")
            };
            let comma = if std::mem::take(&mut first) { "" } else { "," };
            // Writing into a String never fails.
            let _ = write!(
                text,
                "{comma}{{\"offsetX\":{offset_x},\"offsetY\":{offset_y},\"path\":{path},\"rotation\":0,\"x\":{x},\"y\":{y}}}"
            );
        }
    }
    text.push_str("],\"cornerData\":[");
    let mut first = true;
    for y in low..=low + side {
        for x in low..=low + side {
            let comma = if std::mem::take(&mut first) { "" } else { "," };
            let _ = write!(text, "{comma}{{\"type\":0,\"x\":{x},\"y\":{y}}}");
        }
    }
    text.push_str(
        "],\"defaultRendersettings\":\"\",\"dependencies\":[],\"portalData\":[],\"version\":2,\"zoneData\":[],\
         \"zoneSettings\":\"\"}",
    );
    text
}

/// The world cell (x, y) holding the tile's first cell. The tile's cell (i, j) is the world's (x + i, y + j), so a
/// position in the Tile Builder is offset by `CELL_METRES` times this in the world.
pub fn tile_corner(cells: [i32; 2]) -> [i32; 2] {
    cells.map(|side| -(side / 2))
}

/// `text` as a JSON string, quotes included. A tile's name is chosen by the player and may use any script or
/// character.
fn json_string(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for unit in text.chars() {
        match unit {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            // JSON accepts every other character unescaped.
            unit if unit < ' ' => {
                let _ = write!(quoted, "\\u{:04x}", u32::from(unit));
            }
            unit => quoted.push(unit),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(offset: (i32, i32), path: &str, at: (i32, i32)) -> String {
        format!(
            "{{\"offsetX\":{},\"offsetY\":{},\"path\":\"{path}\",\"rotation\":0,\"x\":{},\"y\":{}}}",
            offset.0, offset.1, at.0, at.1
        )
    }

    // Splits the world into its cells and corners.
    fn parts(world: &str) -> (&str, &str) {
        world
            .split_once("],\"cornerData\":[")
            .expect("cells, then corners")
    }

    #[test]
    fn a_one_cell_tile_is_a_one_cell_world_at_the_origin() {
        assert_eq!(
            text("$CONTENT_a/one.tile", [1, 1]),
            "{\"cellData\":[{\"offsetX\":0,\"offsetY\":0,\"path\":\"$CONTENT_a/one.tile\",\"rotation\":0,\"x\":0,\"y\":0}],\
             \"cornerData\":[{\"type\":0,\"x\":0,\"y\":0},{\"type\":0,\"x\":1,\"y\":0},{\"type\":0,\"x\":0,\"y\":1},\
             {\"type\":0,\"x\":1,\"y\":1}],\"defaultRendersettings\":\"\",\"dependencies\":[],\"portalData\":[],\
             \"version\":2,\"zoneData\":[],\"zoneSettings\":\"\"}"
        );
    }

    #[test]
    fn a_rectangle_lies_in_the_middle_of_a_square_world_its_longer_side_wide() {
        let world = text("t", [40, 10]);
        let (cells, corners) = parts(&world);
        assert_eq!(cells.matches("{\"offsetX\"").count(), 40 * 40);
        assert_eq!(cells.matches("\"path\":\"t\"").count(), 40 * 10);
        assert_eq!(corners.matches("{\"type\":0").count(), 41 * 41);
        // The world spans (-20, -20) to (19, 19), the tile (-20, -5) to (19, 4), centred on the origin.
        assert!(cells.contains(&cell((0, 0), "", (-20, -20))));
        assert!(cells.contains(&cell((0, 0), "", (19, 19))));
        assert!(cells.contains(&cell((0, 0), "t", (-20, -5))));
        assert!(cells.contains(&cell((39, 9), "t", (19, 4))));
        assert!(cells.contains(&cell((20, 5), "t", (0, 0))));
        assert!(cells.contains(&cell((0, 0), "", (0, 5))));
        assert!(cells.contains(&cell((0, 0), "", (0, -6))));
        assert!(corners.starts_with("{\"type\":0,\"x\":-20,\"y\":-20},"));
        assert!(corners.contains(",{\"type\":0,\"x\":20,\"y\":20}],\"defaultRendersettings\""));
    }

    #[test]
    fn the_largest_tile_fills_its_world() {
        let world = text("t", [64, 64]);
        let (cells, _) = parts(&world);
        assert_eq!(cells.matches("\"path\":\"t\"").count(), 64 * 64);
        assert!(cells.starts_with(&format!(
            "{{\"cellData\":[{}",
            cell((0, 0), "t", (-32, -32))
        )));
        assert!(cells.ends_with(&cell((63, 63), "t", (31, 31))));
    }

    #[test]
    fn an_odd_side_still_holds_the_origin() {
        let world = text("t", [3, 5]);
        let (cells, _) = parts(&world);
        assert_eq!(cells.matches("{\"offsetX\"").count(), 25);
        assert_eq!(cells.matches("\"path\":\"t\"").count(), 15);
        assert!(cells.contains(&cell((1, 2), "t", (0, 0))));
    }

    #[test]
    fn the_tiles_corner_is_the_cell_its_first_cell_lies_in() {
        for cells in [[1, 1], [3, 5], [40, 10], [64, 64]] {
            let [x, y] = tile_corner(cells);
            assert!(
                text("t", cells).contains(&cell((0, 0), "t", (x, y))),
                "{cells:?}"
            );
        }
        assert_eq!(tile_corner([20, 5]), [-10, -2]);
    }

    #[test]
    fn any_name_is_held_as_the_player_wrote_it() {
        assert_eq!(
            json_string("$CONTENT_a/«іваі» \"q\" \\ \t\u{1f}.tile"),
            "\"$CONTENT_a/«іваі» \\\"q\\\" \\\\ \\u0009\\u001f.tile\""
        );
        assert!(text("a\"b", [1, 1]).contains("\"path\":\"a\\\"b\""));
    }
}
