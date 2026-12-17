//! Every feature's places in the stored exes, compared with the known builds' tables.

use super::*;

fn known(version: &str) -> &'static KnownBuild {
    KNOWN
        .iter()
        .find(|build| build.version == version)
        .expect("a known build")
}

fn rvas(sites: &[(&'static str, &Site)]) -> Vec<(&'static str, u32)> {
    sites.iter().map(|&(name, site)| (name, site.rva)).collect()
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn every_feature_gets_the_known_places_on_every_known_build() {
    for exe in stored() {
        let (version, known) = (exe.version, known(exe.version));
        assert_eq!(
            (exe.discovery.accepted, exe.discovery.functions),
            (FUNCTIONS.len(), FUNCTIONS.len()),
            "{version}"
        );
        let solver = exe.solver();
        let found = [
            ("btDantzigSolver vtable", solver.vtable_rva),
            ("solveMLCP slot", solver.slot_rva),
            ("solveMLCP", solver.solve_mlcp_rva),
        ];
        assert_eq!(&found[..], known.solver, "{version}");
        assert_eq!(rvas(&exe.full_mode().sites()), known.full_mode, "{version}");
        let hold = exe.hold();
        let mut found = rvas(&hold.sites());
        found.push(("tick counters", hold.tick_counters_rva));
        assert_eq!(found, known.hold, "{version}");
        let senders = exe.senders();
        let mut found = rvas(&senders.sites());
        found.push(("motor update", senders.motor_update_rva));
        assert_eq!(found, known.senders, "{version}");
        let manifolds = exe.manifolds();
        let mut found = vec![
            ("island manager vtable", manifolds.island_manager_vtable_rva),
            ("buildAndProcessIslands", manifolds.build_and_process_rva),
        ];
        found.extend(rvas(&manifolds.functions()));
        assert_eq!(found, known.manifolds, "{version}");
        assert_eq!(
            rvas(&exe.tree_pairs().sites()),
            known.tree_pairs,
            "{version}"
        );
        assert_eq!(
            rvas(&exe.trigger_contacts().sites()),
            known.trigger_contacts,
            "{version}"
        );
        let trigger_pairs = exe.trigger_pairs();
        assert_eq!(
            [
                ("convex-convex processCollision", trigger_pairs.process.rva),
                (
                    "convex-convex processCollision slot",
                    trigger_pairs.process_slot_rva
                ),
                ("contact-processed callback", trigger_pairs.processed.rva),
                (
                    "water trigger proxy vtable",
                    trigger_pairs.water_trigger_vtable_rva
                ),
            ],
            known.trigger_pairs,
            "{version}"
        );
        assert_eq!(
            [("body lookup by id", exe.body_index().lookup.rva)],
            known.body_index,
            "{version}"
        );
        assert_eq!(
            rvas(&exe.level_hold().sites()),
            known.level_hold,
            "{version}"
        );
        assert_eq!(rvas(&exe.page_rows().sites()), known.page_rows, "{version}");
        assert_eq!(
            rvas(&exe.display_page().sites()),
            known.display_page,
            "{version}"
        );
        assert_eq!(
            rvas(&exe.client_page().sites()),
            known.client_page,
            "{version}"
        );
        let row = exe.on_off_row();
        let mut found = vec![("OptionsItemOnOff vtable", row.on_off_vtable_rva)];
        found.extend(rvas(&row.sites()));
        assert_eq!(found, known.on_off_row, "{version}");
        let popup = exe.popup();
        let mut found = vec![
            (
                "MainMenuRootGui vtable",
                vtable_of(function::MAIN_MENU_UPDATE, popup.menu_update_slot_rva),
            ),
            ("main menu update slot", popup.menu_update_slot_rva),
            ("PopUpManager instance", popup.manager_instance_rva),
            ("PopUpManager vtable", popup.manager_vtable_rva),
        ];
        found.extend(rvas(&popup.sites()));
        assert_eq!(found, known.popup, "{version}");
        let alert = exe.alert();
        let mut found = vec![
            (
                "PlayState vtable",
                vtable_of(function::PLAY_STATE_UPDATE, alert.play_update_slot_rva),
            ),
            ("PlayState update slot", alert.play_update_slot_rva),
            ("PlayState start slot", alert.play_start_slot_rva),
            ("PlayState lifted slot", alert.play_lifted_slot_rva),
            ("InGameGuiManager instance", alert.manager_instance_rva),
            ("InGameGuiManager vtable", alert.manager_vtable_rva),
            ("HudGui2 vtable", alert.hud_vtable_rva),
        ];
        found.extend(rvas(&alert.sites()));
        assert_eq!(found, known.alert, "{version}");
        let readout = exe.readout();
        let mut found = vec![
            (
                "PlayState vtable",
                vtable_of(function::PLAY_STATE_GUI, readout.play_gui_slot_rva),
            ),
            ("PlayState GUI step slot", readout.play_gui_slot_rva),
            ("HudGui2 vtable", readout.hud_vtable_rva),
            ("tick counters", readout.tick_counters_rva),
            ("PlayState GUI step", readout.play_gui.rva),
        ];
        let strips = readout.strips.as_ref().expect("the strips' places");
        found.push(("Widget vtable", strips.widget_vtable_rva));
        found.extend(rvas(&strips.sites()));
        assert_eq!(found, known.readout, "{version}");
        let row = exe.readout_row();
        let mut found = vec![
            ("OptionsItemDropDown vtable", row.dropdown_vtable_rva),
            ("Holder<PhysicsQuality> vtable", row.holder_vtable_rva),
        ];
        found.extend(rvas(&row.sites()));
        assert_eq!(found, known.readout_row, "{version}");
        let line = exe.menu_line();
        let mut found = vec![
            ("main menu update slot", line.menu_update_slot_rva),
            ("Widget vtable", line.widget_vtable_rva),
        ];
        found.extend(rvas(&line.sites()));
        assert_eq!(found, known.menu_line, "{version}");
        let mods = exe.mods_menu();
        let mut found = vec![
            ("main menu update slot", mods.menu_update_slot_rva),
            ("Widget vtable", mods.widget_vtable_rva),
            ("Button vtable", mods.button_vtable_rva),
            ("ImageBox vtable", mods.image_box_vtable_rva),
            ("EditBox vtable", mods.edit_box_vtable_rva),
        ];
        found.extend(rvas(&mods.sites()));
        assert_eq!(found, known.mods_menu, "{version}");
        assert_eq!(
            [(
                "category test before the Empty entry",
                exe.backpack_none().category_test.rva
            )],
            known.backpack_none,
            "{version}"
        );
        let toggle = exe.gender_toggle();
        let mut found = vec![
            (
                "CharacterCustomizationMenu vtable",
                vtable_of(function::CHARACTER_MENU_UPDATE, toggle.menu_update_slot_rva),
            ),
            ("character menu update slot", toggle.menu_update_slot_rva),
        ];
        found.extend(rvas(&toggle.sites()));
        assert_eq!(found, known.gender_toggle, "{version}");
        assert_eq!(rvas(&exe.pieces().sites()), known.pieces, "{version}");
        let icons = exe.piece_icons();
        assert_eq!(icons.find_widget, line.mygui.find_widget, "{version}");
        assert_eq!(rvas(&icons.sites()), known.piece_icons, "{version}");
        let wire = exe.piece_wire();
        assert_eq!(rvas(&wire.sites()), known.piece_wire, "{version}");
        let layers = exe.piece_layers();
        assert_eq!(rvas(&layers.sites()), known.piece_layers, "{version}");
        let names = exe.piece_names();
        assert_eq!(rvas(&names.sites()), known.piece_names, "{version}");
        let parts = exe.piece_parts();
        assert_eq!(rvas(&parts.sites()), known.piece_parts, "{version}");
        let redress = exe.piece_redress();
        assert_eq!(rvas(&redress.sites()), known.piece_redress, "{version}");
        assert_eq!(rvas(&exe.big_maps().sites()), known.big_maps, "{version}");
        assert_eq!(
            rvas(&exe.streamed_terrain().sites()),
            known.streamed_terrain,
            "{version}"
        );
        let play = exe.editor_play();
        assert_eq!(rvas(&play.sites()), known.editor_play, "{version}");
        assert_eq!(
            rvas(&exe.tile_editor().sites()),
            known.tile_editor,
            "{version}"
        );
        assert_eq!(
            play.icon_folder
                .as_ref()
                .map(|folder| folder.directories_rva),
            Ok(DIRECTORY_MANAGER_RVA),
            "{version}: the DirectoryManager Play's icon folder registers with"
        );
        assert_eq!(
            play.editor_instance_rva,
            exe.big_maps().editor_instance_rva,
            "{version}: the open with checks and the editor's update read one instance"
        );
        for (feature, mygui) in [("readout", &readout.mygui), ("menu line", &line.mygui)] {
            let mut found = vec![("TextBox vtable", mygui.textbox_vtable_rva)];
            found.extend(rvas(&mygui.sites()));
            assert_eq!(found, known.mygui, "{version} {feature}");
        }
    }
}
