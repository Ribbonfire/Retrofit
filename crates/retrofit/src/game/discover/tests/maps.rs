//! Stored exes changed where the map features read them.

use super::*;
use crate::game::build::editor_play::{item, world};

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_change_at_the_world_editor_turns_off_big_maps_alone() {
    for exe in stored() {
        let sites = exe.big_maps();
        let changes = [
            // The call redirected, as another mod would leave it.
            (
                "call",
                sites.centre_call.rva + 1,
                i32::MAX.to_le_bytes().to_vec(),
            ),
            // The instance read pointed outside .data.
            (
                "instance",
                sites.editor_read.rva + 3,
                i32::MAX.to_le_bytes().to_vec(),
            ),
            // The first byte of each function whose body pins a layout.
            ("set centre", sites.set_centre.rva, vec![0xcc]),
            ("finish", sites.surface_finish.rva, vec![0xcc]),
            ("open", sites.world_open.rva, vec![0xcc]),
            ("ground", sites.ground_window.rva, vec![0xcc]),
            ("assets", sites.assets_window.rva, vec![0xcc]),
            // The check on the lowest x compares against another bound.
            ("size", sites.size_checks.rva + 5, vec![0xe1]),
        ];
        for (what, at, bytes) in changes {
            let found = mutant(exe, |_| vec![(at, bytes.clone())]);
            assert_eq!(
                changed(&exe.discovery, &found),
                ["big maps"],
                "{} {what}",
                exe.version
            );
            assert!(found.big_maps.is_err(), "{} {what}", exe.version);
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_change_at_the_world_settings_builder_turns_off_streamed_terrain_alone() {
    for exe in stored() {
        let sites = exe.streamed_terrain();
        // A read's displacement moved by `by`: outside .data, or inside it but off the global's alignment.
        let moved = |site: &Site, at: usize, by: i32| {
            let displacement = i32::from_le_bytes(
                site.bytes[at..at + 4]
                    .try_into()
                    .expect("four bytes of displacement"),
            );
            (
                site.rva + at as u32,
                displacement.wrapping_add(by).to_le_bytes().to_vec(),
            )
        };
        let builder = sites.mode_read.rva - place::WORLD_SETTINGS_MODE_READ.offset;
        let changes = [
            // The builder's first byte: its body pins the settings' and the frame's offsets.
            ("builder", (builder, vec![0xcc])),
            (
                "mode read outside",
                moved(&sites.mode_read, 2, i32::MAX / 2),
            ),
            ("mode read misaligned", moved(&sites.mode_read, 2, 1)),
            (
                "compare outside",
                moved(&sites.settings_done, 3, i32::MAX / 2),
            ),
            ("compare misaligned", moved(&sites.settings_done, 3, 4)),
        ];
        for (what, (at, bytes)) in changes {
            let found = mutant(exe, |_| vec![(at, bytes.clone())]);
            assert_eq!(
                changed(&exe.discovery, &found),
                ["streamed terrain"],
                "{} {what}",
                exe.version
            );
            assert!(found.streamed_terrain.is_err(), "{} {what}", exe.version);
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_world_with_its_items_file_or_its_saved_copy_elsewhere_turns_off_editor_play_alone() {
    // lea rcx, [rdi + 0x310], the string the destructor frees
    let file = with_constant(&[0x48, 0x8d, 0x8f], item::WORLD_FILE, 4);
    // mov rbp, [rcx + 0x18], the copy the document save compares with
    let copy = with_constant(&[0x48, 0x8b, 0x69], world::SAVED, 1);
    change_each_constant(
        vec![
            (function::WORLD_ITEM_DESTROY, file, 3, 1),
            (function::DOCUMENT_SAVE, copy, 3, 2),
        ],
        "editor play",
        |found| found.editor_play.as_ref().err(),
    );
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_change_at_play_from_the_editor_turns_off_editor_play_alone() {
    for exe in stored() {
        let sites = exe.editor_play();
        let [character, _, world_methods, physics] = &sites.bindings;
        let changes = [
            // Redo's add call redirected, as another mod would leave it.
            (
                "redo call",
                sites.redo_add_call.rva + 1,
                i32::MAX.to_le_bytes().to_vec(),
            ),
            // The instance reads pointed outside .data.
            (
                "editor read",
                sites.editor_read.rva + 3,
                i32::MAX.to_le_bytes().to_vec(),
            ),
            (
                "content read",
                sites.content_read.rva + 3,
                i32::MAX.to_le_bytes().to_vec(),
            ),
            // A table's lea pointed outside .rdata, or off a pointer's alignment.
            (
                "character table",
                character.lea.rva + 3,
                i32::MAX.to_le_bytes().to_vec(),
            ),
            (
                "world methods table",
                world_methods.lea.rva + 3,
                (world_methods.table_rva as i32 - (world_methods.lea.rva as i32 + 7) + 4)
                    .to_le_bytes()
                    .to_vec(),
            ),
            // The first byte of each function called or whose body pins a layout.
            ("save", sites.save.rva, vec![0xcc]),
            ("start", sites.start_fill.rva, vec![0xcc]),
            (
                "world builder slot",
                sites.world_builder_next.rva,
                vec![0xcc],
            ),
            ("play state slot", sites.play_state_next.rva, vec![0xcc]),
            ("physics registrar", physics.lea.rva, vec![0xcc]),
            ("auto open", sites.auto_open_browser_call.rva, vec![0xcc]),
            ("culling lookup", sites.culling.lookup.rva, vec![0xcc]),
            // The culling id and registry reads pointed outside .data, and a change to the destructor whose body pins
            // the job's and its node list's offsets.
            (
                "culling id read",
                sites.culling.id_read.rva + 2,
                i32::MAX.to_le_bytes().to_vec(),
            ),
            (
                "culling registry read",
                sites.culling.registry_read.rva + 3,
                i32::MAX.to_le_bytes().to_vec(),
            ),
            (
                "node entity type destructor",
                sites.culling.id_read.rva + 6,
                vec![0xcc],
            ),
        ];
        for (what, at, bytes) in changes {
            let found = mutant(exe, |_| vec![(at, bytes.clone())]);
            // The toolbar add is reached through Redo's call, and the Tile Builder's Play adds its button through it
            // too. The start info fill also pins where the save's path is, which the world notice hook reads for the
            // speed-up row.
            let expected: &[&str] = match what {
                "redo call" => &["editor play", "tile editor"],
                "start" => &["alert", "editor play"],
                _ => &["editor play"],
            };
            if let Ok(alert) = &found.alert {
                assert_eq!(
                    alert.save_path_pinned,
                    what != "start",
                    "{} {what}",
                    exe.version
                );
            }
            assert_eq!(
                changed(&exe.discovery, &found),
                expected,
                "{} {what}",
                exe.version
            );
            assert!(found.editor_play.is_err(), "{} {what}", exe.version);
            let tile = found.tile_editor.as_ref().expect("the tile editor runs on");
            assert_eq!(
                tile.play.is_err(),
                what == "redo call",
                "{} {what}",
                exe.version
            );
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_change_at_play_from_the_tile_builder_turns_off_that_play_alone() {
    for exe in stored() {
        let tile = exe.tile_editor();
        let play = tile.play.as_ref().expect("the tile builder's play");
        let changes = [
            // The clutter tool's add call redirected, as another mod would leave it.
            (
                "last add call",
                play.toolbar_last_add_call.rva + 1,
                i32::MAX.to_le_bytes().to_vec(),
            ),
            // The first byte of each function called or whose body pins a layout.
            ("save menu", play.save_menu_check_call.rva, vec![0xcc]),
            ("save check", play.save_check.rva, vec![0xcc]),
            ("save then", play.save_then_call.rva, vec![0xcc]),
            ("save", play.save.rva, vec![0xcc]),
            ("save as", play.save_as.rva, vec![0xcc]),
            ("path", play.path.rva, vec![0xcc]),
        ];
        for (what, at, bytes) in changes {
            let found = mutant(exe, |_| vec![(at, bytes.clone())]);
            assert_eq!(
                changed(&exe.discovery, &found),
                ["tile editor"],
                "{} {what}",
                exe.version
            );
            let found = found.tile_editor.expect("the tile editor runs on");
            assert!(found.play.is_err(), "{} {what}", exe.version);
            assert_eq!(found.slot, tile.slot, "{} {what}", exe.version);
            assert_eq!(found.new_tile, tile.new_tile, "{} {what}", exe.version);
        }
    }
}

// The objects window's tables may move with the exe's data, and a window whose calls are gone costs only the draw
// distance.
#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn big_maps_run_on_with_the_objects_tables_moved_and_without_the_draw_distance() {
    for exe in stored() {
        let window = routes::find_all(&exe.image())[function::ASSETS_WINDOW].expect("the window");
        let moved = mutant(exe, |_| {
            (FUNCTIONS[function::ASSETS_WINDOW].data.iter())
                .map(|&at| {
                    let table: u32 = exe.image().read_at(window.root + at).expect("readable");
                    (window.root + at, (table + 0x100).to_le_bytes().to_vec())
                })
                .collect()
        });
        assert!(
            moved
                .big_maps
                .as_ref()
                .is_ok_and(|sites| sites.reach.is_ok()),
            "{}",
            exe.version
        );
        let call = exe
            .big_maps()
            .reach
            .as_ref()
            .expect("the reach")
            .windows_call
            .rva;
        let found = mutant(exe, |_| vec![(call + 1, 0_i32.to_le_bytes().to_vec())]);
        assert_eq!(
            changed(&exe.discovery, &found),
            ["big maps"],
            "{}",
            exe.version
        );
        let sites = found.big_maps.as_ref().expect("big maps run on");
        assert!(
            sites.reach.is_err() && sites.new_world.is_ok(),
            "{}",
            exe.version
        );
    }
}
