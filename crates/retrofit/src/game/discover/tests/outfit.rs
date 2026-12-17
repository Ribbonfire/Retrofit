//! Stored exes changed where the outfit features read them.

use super::*;
use crate::game::build::player_manager;

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_category_test_turns_off_the_backpack_none_tile_alone() {
    // The compare with Hats, the `je` (turned into `jae`, as another mod would leave it) and the compare with Facial
    // Hair.
    for (offset, to) in [(2, 0x08), (3, 0x73), (7, 0x03)] {
        for exe in stored() {
            let at = exe.backpack_none().category_test.rva + offset;
            let found = mutant(exe, |_| vec![(at, vec![to])]);
            assert_eq!(
                changed(&exe.discovery, &found),
                ["backpack none"],
                "{} byte {offset}",
                exe.version
            );
            assert_eq!(
                found.backpack_none,
                missing(name(function::ITEMS_FOR_CATEGORY), Why::Candidates(0))
            );
            assert_eq!(found.accepted, FUNCTIONS.len() - 1);
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_retargeted_customization_call_turns_off_the_pieces_alone() {
    // Each call the pieces hook retargets, redirected as another mod would leave it. DirectoryManager's
    // register is found through the folder setup's register call, and editor Play's icon folder uses it too; the Play
    // button keeps working with the game's own icon.
    for exe in stored() {
        let sites = exe.pieces();
        for (site, turned_off) in [
            (&sites.loader_call, &["outfit pieces"][..]),
            (&sites.integrity_call, &["outfit pieces"]),
            (&sites.register_call, &["outfit pieces", "editor play"]),
        ] {
            let found = mutant(exe, |_| {
                vec![(site.rva + 1, i32::MAX.to_le_bytes().to_vec())]
            });
            assert_eq!(
                changed(&exe.discovery, &found),
                turned_off,
                "{} call at {:#x}",
                exe.version,
                site.rva
            );
            assert!(found.pieces.is_err(), "{}", exe.version);
            if turned_off.contains(&"editor play") {
                assert_icon_folder_alone_lost(exe, &found);
            }
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_retargeted_serializer_or_deserializer_call_turns_off_the_piece_wire_alone() {
    // Each of the eight calls redirected, as another mod would leave it.
    for exe in stored() {
        let wire = exe.piece_wire();
        for site in wire.serialize_calls.iter().chain(&wire.deserialize_calls) {
            let found = mutant(exe, |_| {
                vec![(site.rva + 1, i32::MAX.to_le_bytes().to_vec())]
            });
            assert_eq!(
                changed(&exe.discovery, &found),
                ["outfit wire"],
                "{} call at {:#x}",
                exe.version,
                site.rva
            );
            assert!(found.piece_wire.is_err(), "{}", exe.version);
        }
    }
}

// The player lookup the tick reaches pins the offset of the players' list the redress walks.
#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_player_lookup_reading_the_list_elsewhere_turns_off_the_piece_redress_alone() {
    // mov rdx, [r13 + 0x10]
    let needle = with_constant(&[0x49, 0x8b, 0x55], player_manager::PLAYERS, 1);
    for exe in stored() {
        let (found, root) = change_constant(exe, function::PLAYER_LOOKUP, &needle, 3);
        assert_eq!(
            changed(&exe.discovery, &found),
            ["outfit redress"],
            "{}",
            exe.version
        );
        assert_eq!(
            found.piece_redress,
            missing(name(function::PLAYER_LOOKUP), Why::Changed(root))
        );
        assert_eq!(found.accepted, FUNCTIONS.len() - 1, "{}", exe.version);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_retargeted_tick_call_or_a_changed_tick_turns_off_the_piece_redress_alone() {
    for exe in stored() {
        let sites = exe.piece_redress();
        let changes = [
            // The call redirected, as another mod would leave it.
            (
                "call",
                sites.tick_call.rva + 1,
                i32::MAX.to_le_bytes().to_vec(),
            ),
            // The tick's first byte: its body pins a player's fields.
            ("tick", sites.tick.rva, vec![0xcc]),
        ];
        for (what, at, bytes) in changes {
            let found = mutant(exe, |_| vec![(at, bytes.clone())]);
            assert_eq!(
                changed(&exe.discovery, &found),
                ["outfit redress"],
                "{} {what}",
                exe.version
            );
            assert!(found.piece_redress.is_err(), "{} {what}", exe.version);
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_retargeted_tile_draw_delegate_turns_off_the_piece_icons_and_layers_alone() {
    // The `lea`'s displacement, pointed elsewhere, as another mod would leave it. The layers go too: their frames are
    // drawn in the tile draw, and their Button calls are found through it.
    for exe in stored() {
        let site = exe.piece_icons().draw_delegate.rva;
        let found = mutant(exe, |_| vec![(site + 3, i32::MAX.to_le_bytes().to_vec())]);
        assert_eq!(
            changed(&exe.discovery, &found),
            ["outfit icons", "outfit layers"],
            "{}",
            exe.version
        );
        assert!(found.piece_icons.is_err(), "{}", exe.version);
        assert!(found.piece_layers.is_err(), "{}", exe.version);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_character_menu_update_or_gender_group_select_turns_off_the_gender_toggle_alone() {
    // Each function's first byte, as another mod's detour would leave it.
    for exe in stored() {
        let toggle = exe.gender_toggle();
        for (what, at) in [
            ("update", toggle.menu_update.rva),
            ("select", toggle.group_select.rva),
        ] {
            let found = mutant(exe, |_| vec![(at, vec![0xcc])]);
            assert_eq!(
                changed(&exe.discovery, &found),
                ["gender toggle"],
                "{} {what}",
                exe.version
            );
            assert!(found.gender_toggle.is_err(), "{} {what}", exe.version);
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_retargeted_tile_pick_delegate_turns_off_the_piece_layers_alone() {
    // The pick's `lea`, pointed elsewhere: the icons, in the same function, stay.
    for exe in stored() {
        let site = exe.piece_layers().pick_delegate.rva;
        let found = mutant(exe, |_| vec![(site + 3, i32::MAX.to_le_bytes().to_vec())]);
        assert_eq!(
            changed(&exe.discovery, &found),
            ["outfit layers"],
            "{}",
            exe.version
        );
        assert!(found.piece_layers.is_err(), "{}", exe.version);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_descriptions_load_or_string_copy_turns_off_the_piece_names_alone() {
    // Each function's first byte, as another mod's detour would leave it.
    for exe in stored() {
        let names = exe.piece_names();
        for (what, at) in [("load", names.load.rva), ("copy", names.copy.rva)] {
            let found = mutant(exe, |_| vec![(at, vec![0xcc])]);
            assert_eq!(
                changed(&exe.discovery, &found),
                ["outfit names"],
                "{} {what}",
                exe.version
            );
            assert!(found.piece_names.is_err(), "{} {what}", exe.version);
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_part_load_or_its_by_id_call_turns_off_the_piece_parts_alone() {
    // The load's first byte, as another mod's detour would leave it, and the by-id call turned into another
    // instruction.
    for exe in stored() {
        let parts = exe.piece_parts();
        for (what, at) in [("load", parts.load.rva), ("call", parts.load_calls[1].rva)] {
            let found = mutant(exe, |_| vec![(at, vec![0xcc])]);
            assert_eq!(
                changed(&exe.discovery, &found),
                ["outfit parts"],
                "{} {what}",
                exe.version
            );
            assert!(found.piece_parts.is_err(), "{} {what}", exe.version);
        }
    }
}
