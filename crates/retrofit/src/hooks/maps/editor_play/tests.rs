use std::f32::consts::{FRAC_PI_2, PI};

use super::spawn::{Spot, entry};
use super::start::{start_data, world_file};
use crate::game::test_image::{RDATA, TEXT, TestImage};

const WORLD: [i32; 4] = [-30, 30, -100, 100];

#[test]
fn the_spot_is_under_the_eye_and_faces_where_the_camera_looks() {
    let spot = Spot::under_camera([100.0, -50.0, 900.0], [100.0, 50.0], WORLD);
    assert_eq!((spot.x, spot.y), (100.0, -50.0));
    // Looking along +y: SurvivalGame's yaw of a node facing +y is 0.
    assert!(spot.yaw.abs() < 1e-6, "{spot:?}");
    let east = Spot::under_camera([0.0, 0.0, 10.0], [10.0, 0.0], WORLD);
    assert!((east.yaw + FRAC_PI_2).abs() < 1e-6, "{east:?}");
    let west = Spot::under_camera([0.0, 0.0, 10.0], [-10.0, 0.0], WORLD);
    assert!((west.yaw - FRAC_PI_2).abs() < 1e-6, "{west:?}");
    let south = Spot::under_camera([0.0, 0.0, 10.0], [0.0, -10.0], WORLD);
    assert!((south.yaw.abs() - PI).abs() < 1e-6, "{south:?}");
}

#[test]
fn a_camera_looking_straight_down_keeps_the_yaw_at_zero() {
    let spot = Spot::under_camera([5.0, 6.0, 300.0], [5.0, 6.0], WORLD);
    assert_eq!(
        spot,
        Spot {
            x: 5.0,
            y: 6.0,
            yaw: 0.0
        }
    );
}

#[test]
fn a_camera_outside_the_world_puts_the_spot_two_metres_inside_its_edge() {
    // The editor's orbit camera stands 1131 m out from what it looks at by default.
    let spot = Spot::under_camera([-2500.0, 7000.0, 1131.0], [0.0, 0.0], WORLD);
    assert_eq!((spot.x, spot.y), (-30.0 * 64.0 + 2.0, 100.0 * 64.0 - 2.0));
    // An empty world (no bounds yet) leaves the eye as it is.
    let open = Spot::under_camera([-2500.0, 7000.0, 1131.0], [0.0, 0.0], [0; 4]);
    assert_eq!((open.x, open.y), (-2500.0, 7000.0));
}

#[test]
fn the_cell_is_the_spots_64_metre_square_rounded_down() {
    let cell = |x, y| Spot { x, y, yaw: 0.0 }.cell();
    assert_eq!(cell(16.0, 16.0), [0.0, 0.0]);
    assert_eq!(cell(63.9, 64.0), [0.0, 1.0]);
    assert_eq!(cell(-0.5, -64.0), [-1.0, -1.0]);
    assert_eq!(cell(-800.0, 1278.0), [-13.0, 19.0]);
}

#[test]
fn only_a_content_world_file_goes_into_the_start() {
    let file = "$CONTENT_039c78ac-0fbb-465a-bd01-fb983193b2a1/retrofit nw 60x200.world";
    assert_eq!(world_file(file.as_bytes()), Some(file));
    assert_eq!(start_data(file), format!("{{\"worldFile\":\"{file}\"}}"));
    for named in [
        "$CONTENT_229ee297-c96b-40b0-bc29-6c8e93bc9275/іваі.world",
        "$CONTENT_abc/Größe ① 世界.world",
    ] {
        assert_eq!(
            world_file(named.as_bytes()),
            Some(named),
            "a name in any script"
        );
    }
    for odd in [
        &b"C:/Users/someone/Worlds/x.world"[..],
        b"$CONTENT_abc/x.blueprint",
        b"$CONTENT_abc/x\".world",
        b"$CONTENT_abc\\x.world",
        b"$CONTENT_abc/x\n.world",
        b"$CONTENT_abc/x\t.world",
        b"$CONTENT_abc/x\x7f.world",
        "$CONTENT_abc/x\u{85}.world".as_bytes(),
        b"$CONTENT_abc/\xff.world",
        b"",
    ] {
        assert_eq!(world_file(odd), None, "{odd:?}");
    }
}

// A binding table at `table` in .rdata, its names in .rdata too, its functions in .text.
fn image_with_table(table: u32, names: &[&str]) -> TestImage {
    let mut image = TestImage::new();
    let mut name_at = RDATA + 0x400;
    for (index, name) in names.iter().enumerate() {
        let mut bytes = name.as_bytes().to_vec();
        bytes.push(0);
        image.put(name_at, &bytes);
        let at = table + 16 * index as u32;
        image.put_pointer(at, name_at);
        image.put_pointer(at + 8, TEXT + 0x10 * index as u32);
        name_at += bytes.len() as u32;
    }
    image
}

#[test]
fn the_entry_is_found_by_its_name_up_to_the_tables_end() {
    let table = RDATA + 0x100;
    let test = image_with_table(table, &["createUnit", "createCharacter", "getCharacter"]);
    let image = test.image();
    assert_eq!(
        entry(&image, table, "createCharacter"),
        Some((
            table + 16 + 8,
            (test.base() + u64::from(TEXT) + 0x10) as usize
        ))
    );
    // A name that only starts like one in the table, or none at all.
    assert_eq!(entry(&image, table, "create"), None);
    assert_eq!(entry(&image, table, "loadCell"), None);
}

#[test]
fn a_name_past_the_tables_two_nulls_is_not_its_entry() {
    let table = RDATA + 0x100;
    let mut test = image_with_table(table, &["loadCell", "spherecast"]);
    // The table ends after its first entry; the second lies past its end.
    test.put(table + 16, &[0; 16]);
    test.put_pointer(table + 32, RDATA + 0x409);
    let image = test.image();
    assert_eq!(entry(&image, table, "spherecast"), None);
    assert_eq!(
        entry(&image, table, "loadCell").map(|(cell, _)| cell),
        Some(table + 8)
    );
}
