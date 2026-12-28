//! Stored exes changed where the popup, the alert, the readout, the main menu's line or the MODS menu read them.

use super::*;

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_hooked_main_menu_slot_turns_off_the_popup_and_the_menu_line_a_hooked_popup_slot_the_popup_alone()
 {
    const HOOK: u64 = 0x7ff8_0000_6000;
    fn menu(sites: &PopupSites) -> u32 {
        vtable_of(function::MAIN_MENU_UPDATE, sites.menu_update_slot_rva)
    }
    fn manager(sites: &PopupSites) -> u32 {
        sites.manager_vtable_rva
    }
    type Vtable = fn(&PopupSites) -> u32;
    let cases: [(usize, Vtable, &[&str]); 2] = [
        (
            function::MAIN_MENU_UPDATE,
            menu,
            &["popup", "menu line", "MODS menu"],
        ),
        (function::OK_POPUP, manager, &["popup"]),
    ];
    for (function, vtable, turned_off) in cases {
        let (_, slot) = rtti_route(function);
        for exe in stored() {
            let slot = rtti::slot_rva(vtable(exe.popup()), slot).expect("a slot");
            let found = mutant(exe, |_| vec![(slot, HOOK.to_le_bytes().to_vec())]);
            assert_eq!(
                changed(&exe.discovery, &found),
                turned_off,
                "{}",
                exe.version
            );
            assert_eq!(found.popup, missing(name(function), Why::SlotHolds(HOOK)));
            if turned_off.contains(&"menu line") {
                assert_eq!(
                    found.menu_line,
                    missing(name(function), Why::SlotHolds(HOOK))
                );
                assert_eq!(
                    found.mods_menu.as_ref().err(),
                    found.menu_line.as_ref().err()
                );
            }
            assert_eq!(found.accepted, FUNCTIONS.len() - 1);
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_ok_popup_turns_off_the_popup_alone() {
    for exe in stored() {
        let ok = exe.popup().ok_popup.rva;
        let found = mutant(exe, |image| {
            // sub rsp, 0x320 becomes sub rsp, 0x328.
            assert_eq!(image.read_at::<u8>(ok + 0x1b), Some(0x20));
            vec![(ok + 0x1b, vec![0x28])]
        });
        assert_eq!(
            changed(&exe.discovery, &found),
            ["popup"],
            "{}",
            exe.version
        );
        assert_eq!(
            found.popup,
            missing(name(function::OK_POPUP), Why::Changed(ok))
        );
        assert_eq!(found.accepted, FUNCTIONS.len() - 1);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_yes_no_popup_leaves_the_popup_without_its_question() {
    for exe in stored() {
        let original = exe.popup();
        let yes_no = original.yes_no_popup.as_ref().expect("a YES/NO popup").rva;
        let found = mutant(exe, |image| {
            // sub rsp, 0x1c8 becomes sub rsp, 0x1d0.
            assert_eq!(image.read_at::<u8>(yes_no + 0xc), Some(0xc8));
            vec![(yes_no + 0xc, vec![0xd0])]
        });
        let popup = found.popup.as_ref().expect("the popup stays");
        assert_eq!(popup.yes_no_popup, None, "{}", exe.version);
        assert_eq!(popup.ok_popup, original.ok_popup, "{}", exe.version);
        assert_eq!(found.accepted, FUNCTIONS.len() - 1);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_manager_read_pointing_off_an_aligned_data_pointer_turns_off_its_feature_alone() {
    type Lacks = fn(&Discovery) -> Option<&Missing>;
    for exe in stored() {
        let (popup, alert) = (exe.popup(), exe.alert());
        let cases: [(&Site, u32, &str, &str, Lacks); 2] = [
            (
                &popup.manager_read,
                popup.manager_instance_rva,
                "popup",
                "PopUpManager's instance",
                |found| found.popup.as_ref().err(),
            ),
            (
                &alert.manager_read,
                alert.manager_instance_rva,
                "alert",
                "InGameGuiManager's instance",
                |found| found.alert.as_ref().err(),
            ),
        ];
        for (read, instance, feature, what, lacks) in cases {
            let field = read.rva + 3;
            let end = read.rva + read.bytes.len() as u32;
            for (target, why) in [
                (0x1000, "into the code"),
                (instance + 4, "half a pointer on"),
            ] {
                let found = mutant(exe, |_| {
                    let displacement = target.wrapping_sub(end) as i32;
                    vec![(field, displacement.to_le_bytes().to_vec())]
                });
                assert_eq!(
                    changed(&exe.discovery, &found),
                    [feature],
                    "{} {why}",
                    exe.version
                );
                assert_eq!(
                    lacks(&found),
                    Some(&Missing {
                        what,
                        why: Why::Misplaced(target)
                    }),
                    "{feature} {why}"
                );
                // The digest zeroes the displacement, so the reading function is still accepted.
                assert_eq!(found.accepted, FUNCTIONS.len(), "{feature} {why}");
            }
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_hooked_alert_or_timer_slot_turns_off_the_alert_alone() {
    const HOOK: u64 = 0x7ff8_0000_7000;
    fn manager(sites: &AlertSites) -> u32 {
        sites.manager_vtable_rva
    }
    fn hud(sites: &AlertSites) -> u32 {
        sites.hud_vtable_rva
    }
    type Vtable = fn(&AlertSites) -> u32;
    let cases: [(usize, Vtable); 2] = [
        (function::ALERT_TEXT, manager),
        (function::HUD_ALERT_TIMER, hud),
    ];
    for (function, vtable) in cases {
        let (_, slot) = rtti_route(function);
        for exe in stored() {
            let slot = rtti::slot_rva(vtable(exe.alert()), slot).expect("a slot");
            let found = mutant(exe, |_| vec![(slot, HOOK.to_le_bytes().to_vec())]);
            assert_eq!(
                changed(&exe.discovery, &found),
                ["alert"],
                "{}",
                exe.version
            );
            assert_eq!(found.alert, missing(name(function), Why::SlotHolds(HOOK)));
            assert_eq!(found.accepted, FUNCTIONS.len() - 1);
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_hooked_play_state_update_turns_off_the_alert_and_the_level_hold_reached_through_it() {
    const HOOK: u64 = 0x7ff8_0000_8000;
    for exe in stored() {
        let slot = exe.alert().play_update_slot_rva;
        let found = mutant(exe, |_| vec![(slot, HOOK.to_le_bytes().to_vec())]);
        assert_eq!(
            changed(&exe.discovery, &found),
            ["level hold", "alert", "readout"],
            "{}",
            exe.version
        );
        let hooked = Missing {
            what: name(function::PLAY_STATE_UPDATE),
            why: Why::SlotHolds(HOOK),
        };
        assert_eq!(found.alert, Err(hooked.clone()));
        assert_eq!(found.level_hold, Err(hooked));
        assert_without_the_level(exe, found.readout);
        // The update, the hang check reached through it and the world tick reached through that.
        assert_eq!(found.accepted, FUNCTIONS.len() - 3);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_hooked_play_state_start_or_lifted_slot_turns_off_the_alert_alone() {
    const HOOK: u64 = 0x7ff8_0000_9000;
    type FoundSlot = fn(&AlertSites) -> u32;
    let cases: [(usize, FoundSlot); 2] = [
        (function::PLAY_STATE_START, |sites| {
            sites.play_start_slot_rva
        }),
        (function::PLAY_STATE_LIFTED, |sites| {
            sites.play_lifted_slot_rva
        }),
    ];
    for (function, found_slot) in cases {
        for exe in stored() {
            let slot = found_slot(exe.alert());
            let found = mutant(exe, |_| vec![(slot, HOOK.to_le_bytes().to_vec())]);
            assert_eq!(
                changed(&exe.discovery, &found),
                ["alert"],
                "{}",
                exe.version
            );
            assert_eq!(found.alert, missing(name(function), Why::SlotHolds(HOOK)));
            assert_eq!(found.accepted, FUNCTIONS.len() - 1);
        }
    }
}

// The alert's two offsets are constants (`MANAGER_HUD_OFFSET`, `HUD_ALERT_SECONDS_OFFSET`): a function using other
// offsets is not the reference's, so the alert turns off.
#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn an_alert_or_timer_with_another_offset_turns_off_the_alert_alone() {
    // mov rbx, [rcx + 0x20] reads the HUD at +0x28; the timer's +0x19c becomes +0x1a0.
    let cases = [
        (function::ALERT_TEXT, &[0x48, 0x8b, 0x59, 0x20][..], 3, 0x28),
        (
            function::HUD_ALERT_TIMER,
            &[0x9c, 0x01, 0x00, 0x00],
            0,
            0xa0,
        ),
    ];
    for (function, needle, at, new) in cases {
        for exe in stored() {
            let root = routes::find_all(&exe.image())[function]
                .expect("the function")
                .root;
            let found = mutant(exe, |image| {
                let code: Vec<u8> = image.read_array(root, 0x40).expect("its first bytes");
                let offset = code
                    .windows(needle.len())
                    .position(|window| window == needle)
                    .unwrap_or_else(|| {
                        panic!("{}: {needle:x?} in {}", exe.version, name(function))
                    });
                vec![(root + offset as u32 + at, vec![new])]
            });
            assert_eq!(
                changed(&exe.discovery, &found),
                ["alert"],
                "{} {}",
                exe.version,
                name(function)
            );
            assert_eq!(found.alert, missing(name(function), Why::Changed(root)));
            assert_eq!(found.accepted, FUNCTIONS.len() - 1);
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_hooked_play_state_gui_slot_turns_off_the_readout_alone_a_hooked_textbox_slot_the_menu_line_too()
 {
    const HOOK: u64 = 0x7ff8_0000_a000;
    type Vtable = fn(&ReadoutSites) -> u32;
    // Each slot, how many functions are lost with it (the GUI step's frame and the manager's update are reached through
    // the step), and what turns off: the main menu line uses MyGUI's functions, not the step.
    let cases: [(usize, Vtable, usize, &[&str]); 2] = [
        (
            function::PLAY_STATE_GUI,
            |sites| vtable_of(function::PLAY_STATE_GUI, sites.play_gui_slot_rva),
            3,
            &["readout"],
        ),
        (
            function::TEXTBOX_SET_VISIBLE,
            |sites| sites.mygui.textbox_vtable_rva,
            1,
            // The size windows' boxes are MyGUI's too (`big maps` and `tile editor` keep their windows without them).
            &[
                "readout",
                "menu line",
                "MODS menu",
                "big maps",
                "tile editor",
            ],
        ),
    ];
    for (function, vtable, lost, turned_off) in cases {
        let (_, slot) = rtti_route(function);
        for exe in stored() {
            let slot = rtti::slot_rva(vtable(exe.readout()), slot).expect("a slot");
            let found = mutant(exe, |_| vec![(slot, HOOK.to_le_bytes().to_vec())]);
            assert_eq!(
                changed(&exe.discovery, &found),
                turned_off,
                "{}",
                exe.version
            );
            assert_eq!(found.readout, missing(name(function), Why::SlotHolds(HOOK)));
            if turned_off.contains(&"menu line") {
                assert_eq!(
                    found.menu_line,
                    missing(name(function), Why::SlotHolds(HOOK))
                );
                assert_eq!(
                    found.mods_menu.as_ref().err(),
                    found.menu_line.as_ref().err()
                );
            }
            assert_eq!(found.accepted, FUNCTIONS.len() - lost);
        }
    }
}

// The Detailed readout's strips are built and drawn with Widget's and TextBox's functions (`build::StripSites`), and
// the main menu line uses Widget's vtable and setCoord too (`build::MenuLineSites`). With one of them hooked or
// changed, the readout keeps running without its strips, and the line turns off where it shares the function. Widget's
// setPropertyOverride is also the route to the focus setters every text box needs, so with it hooked the whole readout
// turns off.
#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_hooked_or_changed_widget_function_leaves_the_readout_without_strips_and_the_menu_line_where_shared()
 {
    const HOOK: u64 = 0x7ff8_0000_c000;
    for exe in stored() {
        let readout = exe.readout();
        let strips = readout.strips.as_ref().expect("the strips' places");
        // Each slot, how many functions are lost with it (setColour, setAlpha and the focus setters are reached through
        // Widget's), and what turns off: the New World window's row of sides (in big maps) fills its boxes with
        // Widget's setColour too.
        for (function, vtable, lost, turned_off) in [
            (
                function::WIDGET_PROPERTY,
                strips.widget_vtable_rva,
                5,
                &[
                    "readout",
                    "menu line",
                    "MODS menu",
                    "big maps",
                    "tile editor",
                ][..],
            ),
            (
                function::TEXTBOX_TEXT_SIZE,
                readout.mygui.textbox_vtable_rva,
                1,
                &["readout"],
            ),
        ] {
            let (_, slot) = rtti_route(function);
            let slot = rtti::slot_rva(vtable, slot).expect("a slot");
            let found = mutant(exe, |_| vec![(slot, HOOK.to_le_bytes().to_vec())]);
            assert_eq!(
                changed(&exe.discovery, &found),
                turned_off,
                "{} {}",
                exe.version,
                name(function)
            );
            if turned_off.contains(&"big maps") {
                let big_maps = found.big_maps.as_ref().expect("big maps runs on");
                assert!(
                    big_maps.new_world.is_err(),
                    "{}: the New World row alone goes",
                    exe.version
                );
                let tile = found.tile_editor.as_ref().expect("the tile editor runs on");
                assert!(
                    tile.new_tile.is_err(),
                    "{}: the New Tile row alone goes",
                    exe.version
                );
            }
            if turned_off == ["readout"] {
                assert_readout_without_strips(exe, found.readout);
            } else {
                assert_eq!(found.readout, missing(name(function), Why::SlotHolds(HOOK)));
                assert_eq!(
                    found.menu_line,
                    missing(name(function), Why::SlotHolds(HOOK))
                );
                assert_eq!(
                    found.mods_menu.as_ref().err(),
                    found.menu_line.as_ref().err()
                );
            }
            assert_eq!(found.accepted, FUNCTIONS.len() - lost, "{}", name(function));
        }
        // add rcx, 0x1e0: setColour's colour goes elsewhere in the widget.
        let (found, _) = change_constant(
            exe,
            function::WIDGET_SET_COLOUR,
            &with_constant(&[0x48, 0x81, 0xc1], 0x1e0, 4),
            3,
        );
        // The MODS panel is tinted with setColour too.
        assert_eq!(
            changed(&exe.discovery, &found),
            ["readout", "MODS menu", "big maps", "tile editor"],
            "{}",
            exe.version
        );
        let lost = found
            .mods_menu
            .as_ref()
            .expect_err("no MODS panel without setColour");
        assert_eq!(
            lost.what,
            name(function::WIDGET_SET_COLOUR),
            "{}",
            exe.version
        );
        let big_maps = found.big_maps.as_ref().expect("big maps runs on");
        assert!(
            big_maps.new_world.is_err(),
            "{}: the New World row goes without its fills' colour",
            exe.version
        );
        let tile = found.tile_editor.as_ref().expect("the tile editor runs on");
        assert!(
            tile.new_tile.is_err(),
            "{}: so does the New Tile row",
            exe.version
        );
        assert_readout_without_strips(exe, found.readout);
        assert_eq!(found.accepted, FUNCTIONS.len() - 1);
        // setCoord, which both use for placement, gets another body.
        let set_coord =
            routes::find_all(&exe.image())[function::WIDGET_SET_COORD].expect("setCoord");
        let found = mutant(exe, |_| vec![(set_coord.root, vec![0xcc])]);
        assert_eq!(
            changed(&exe.discovery, &found),
            ["readout", "menu line", "MODS menu"],
            "{}",
            exe.version
        );
        assert_readout_without_strips(exe, found.readout);
        let lost = found.menu_line.expect_err("no line without setCoord");
        assert_eq!(
            lost.what,
            name(function::WIDGET_SET_COORD),
            "{}",
            exe.version
        );
        assert_eq!(found.accepted, FUNCTIONS.len() - 1);
    }
}

// The MODS button takes Button's and ImageBox's vtables from their setPropertyOverride slots (`build::mods_menu`): with
// either one hooked, only the button turns off.
#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_hooked_button_or_image_box_slot_turns_off_the_mods_button_alone() {
    const HOOK: u64 = 0x7ff8_0000_e000;
    for exe in stored() {
        let sites = exe.mods_menu();
        for (function, vtable) in [
            (function::BUTTON_PROPERTY, sites.button_vtable_rva),
            (function::IMAGE_BOX_PROPERTY, sites.image_box_vtable_rva),
        ] {
            let (_, slot) = rtti_route(function);
            let slot = rtti::slot_rva(vtable, slot).expect("a slot");
            let found = mutant(exe, |_| vec![(slot, HOOK.to_le_bytes().to_vec())]);
            assert_eq!(
                changed(&exe.discovery, &found),
                ["MODS menu"],
                "{} {}",
                exe.version,
                name(function)
            );
            assert_eq!(
                found.mods_menu,
                missing(name(function), Why::SlotHolds(HOOK))
            );
            assert_eq!(found.accepted, FUNCTIONS.len() - 1, "{}", name(function));
        }
    }
}

// The main menu line's offsets are pinned by GuiBase's find, TextBox's text region and Widget's setCoord
// (`build::menu_line`). With one of them hooked or reading elsewhere, the line turns off, and so do the readout's
// strips where they share the function.
#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_hooked_or_changed_menu_line_function_turns_off_the_menu_line_and_what_shares_it() {
    const HOOK: u64 = 0x7ff8_0000_d000;
    for exe in stored() {
        let menu = vtable_of(function::MAIN_MENU_UPDATE, exe.popup().menu_update_slot_rva);
        let textbox = exe.menu_line().mygui.textbox_vtable_rva;
        for (function, vtable) in [
            (function::MAIN_MENU_ROOT_FIND, menu),
            (function::TEXTBOX_TEXT_REGION, textbox),
        ] {
            let (_, slot) = rtti_route(function);
            let slot = rtti::slot_rva(vtable, slot).expect("a slot");
            let found = mutant(exe, |_| vec![(slot, HOOK.to_le_bytes().to_vec())]);
            assert_eq!(
                changed(&exe.discovery, &found),
                ["menu line", "MODS menu"],
                "{} {}",
                exe.version,
                name(function)
            );
            assert_eq!(
                found.menu_line,
                missing(name(function), Why::SlotHolds(HOOK))
            );
            assert_eq!(found.accepted, FUNCTIONS.len() - 1, "{}", name(function));
        }
        for (function, needle, at, turned_off) in [
            // mov rcx, [rbx + 8]: the root findWidget searches under.
            (
                function::MAIN_MENU_ROOT_FIND,
                with_constant(&[0x48, 0x8b, 0x4b], MENU_ROOT_OFFSET, 1),
                3,
                &["menu line", "MODS menu"][..],
            ),
            // mov ecx, [rax + 0x18]: the IntCoord's left in its ICroppedRectangle.
            (
                function::TEXTBOX_TEXT_REGION,
                with_constant(&[0x8b, 0x48], RECTANGLE_COORD_OFFSET, 1),
                2,
                &["menu line", "MODS menu"],
            ),
            // add rcx, 8: setCoord's ICroppedRectangle base, which the strips place their bars with too.
            (
                function::WIDGET_SET_COORD,
                with_constant(&[0x48, 0x83, 0xc1], WIDGET_RECTANGLE_OFFSET, 1),
                3,
                &["readout", "menu line", "MODS menu"],
            ),
        ] {
            let (found, root) = change_constant(exe, function, &needle, at);
            assert_eq!(
                changed(&exe.discovery, &found),
                turned_off,
                "{} {}",
                exe.version,
                name(function)
            );
            // setCoord is found by its body alone, the others along a route.
            let why = if function == function::WIDGET_SET_COORD {
                Why::Candidates(0)
            } else {
                Why::Changed(root)
            };
            assert_eq!(found.menu_line, missing(name(function), why));
            if turned_off.contains(&"readout") {
                assert_readout_without_strips(exe, found.readout);
            }
            assert_eq!(found.accepted, FUNCTIONS.len() - 1, "{}", name(function));
        }
    }
}

// The readout `found` is the stored exe's but for its strips, which it lost.
fn assert_readout_without_strips(exe: &StoredExe, found: Result<ReadoutSites, Missing>) {
    let found = found.expect("the readout runs on");
    assert!(found.strips.is_none(), "{} strips", exe.version);
    let original = exe.readout();
    let copy = |site: &Site| Site {
        rva: site.rva,
        bytes: site.bytes.clone(),
    };
    let strips = original.strips.as_ref().map(|strips| StripSites {
        widget_vtable_rva: strips.widget_vtable_rva,
        set_colour: copy(&strips.set_colour),
        set_alpha: copy(&strips.set_alpha),
        set_coord: copy(&strips.set_coord),
        text_size: copy(&strips.text_size),
    });
    assert_eq!(
        &ReadoutSites { strips, ..found },
        original,
        "{}",
        exe.version
    );
}

// The readout follows the game's pointers from PlayState to the HUD at constant offsets (`build::readout`, and the
// alert's `MANAGER_HUD_OFFSET`).
#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_readout_function_using_another_offset_turns_off_the_readout_alone() {
    let cases = vec![
        // mov rcx, [rcx + 0x2e0]
        (
            function::PLAY_STATE_GUI,
            with_constant(&[0x48, 0x8b, 0x89], PLAY_STATE_GUI_OFFSET, 4),
            3,
            3,
        ),
        // mov rcx, [r13 + 0x1f0]
        (
            function::GUI_FRAME,
            with_constant(&[0x49, 0x8b, 0x8d], GUI_MANAGER_OFFSET, 4),
            3,
            2,
        ),
        // mov rsi, [rdi + 0x20], the HUD the flag is stored in
        (
            function::GUI_MANAGER_UPDATE,
            with_constant(&[0x48, 0x8b, 0x77], MANAGER_HUD_OFFSET, 1),
            3,
            1,
        ),
        // mov al, 1; mov [rsi + 0x70], al
        (
            function::GUI_MANAGER_UPDATE,
            with_constant(&[0xb0, 0x01, 0x88, 0x46], HUD_HIDDEN_OFFSET, 1),
            4,
            1,
        ),
    ];
    change_each_constant(cases, "readout", |found| found.readout.as_ref().err());
}

// The HUD's build stores its root at `HUD_ROOT_OFFSET`. The main menu's line and the MODS button, made with the same
// MyGUI functions, need nothing of the HUD's.
#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_hud_root_offset_turns_off_the_readout_alone() {
    // mov [rsi + 8], rax: the root, after the call that made it
    let needle = with_constant(&[0x48, 0x89, 0x46], HUD_ROOT_OFFSET, 1);
    change_each_constant(
        vec![(function::HUD_BUILD, needle, 3, 1)],
        "readout",
        |found| found.readout.as_ref().err(),
    );
}

// The Detailed readout reads the physics level through the hang check's, the world tick's and the physics step's
// offsets (`build::readout`). With one of them changed, the readout keeps running without the level, and the other
// features that use the changed function turn off. The world tick is reached through the hang check, so it is lost
// along with it.
#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_level_function_using_another_offset_leaves_the_readout_without_the_level() {
    let hang_check = &["level hold", "alert", "readout"][..];
    let lost = |function| {
        if function == function::HANG_CHECK {
            2
        } else {
            1
        }
    };
    let cases = [
        // mov rdi, [r12 + 0x1a8]
        (
            function::HANG_CHECK,
            with_constant(&[0x49, 0x8b, 0xbc, 0x24], GUI_WORLDS_OFFSET, 4),
            4,
            hang_check,
        ),
        // mov rdi, [rdi + 0xd0]
        (
            function::HANG_CHECK,
            with_constant(&[0x48, 0x8b, 0xbf], WORLD_LIST_OFFSET, 4),
            3,
            hang_check,
        ),
        // mov r8d, esi; mov rcx, [rbx + 0x18]
        (
            function::HANG_CHECK,
            with_constant(
                &[0x44, 0x8b, 0xc6, 0x48, 0x8b, 0x4b],
                WORLD_NODE_WORLD_OFFSET,
                1,
            ),
            6,
            hang_check,
        ),
        // mov rcx, [rcx + 0x468]
        (
            function::WORLD_TICK,
            with_constant(&[0x48, 0x8b, 0x89], WORLD_PHYSICS_OFFSET, 4),
            3,
            &["readout"],
        ),
        // mov eax, [rsi + 0x330]
        (
            function::PHYSICS_STEP,
            with_constant(&[0x8b, 0x86], PHYSICS_LEVEL_OFFSET, 4),
            2,
            &["trigger once", "level hold", "readout"],
        ),
    ];
    for (function, needle, at, features) in cases {
        for exe in stored() {
            let (found, root) = change_constant(exe, function, &needle, at);
            assert_eq!(
                changed(&exe.discovery, &found),
                features,
                "{} {}",
                exe.version,
                name(function)
            );
            if features.contains(&"level hold") {
                assert_eq!(
                    found.level_hold,
                    missing(name(function), Why::Changed(root))
                );
            }
            assert_without_the_level(exe, found.readout);
            assert_eq!(
                found.accepted,
                FUNCTIONS.len() - lost(function),
                "{}",
                name(function)
            );
        }
    }
}
