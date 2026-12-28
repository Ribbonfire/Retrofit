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
        let impulse_queue = exe.impulse_queue();
        assert_eq!(
            [
                ("impulse queue turn", impulse_queue.turn.rva),
                ("impulse queue turn call", impulse_queue.turn_call.rva),
            ],
            known.impulse_queue,
            "{version}"
        );
        let row_solve = exe.row_solve();
        assert_eq!(
            [
                ("row iterations", row_solve.iterations.rva),
                ("row function with two limits", row_solve.both_limits.rva),
                ("row function with a lower limit", row_solve.lower_limit.rva),
            ],
            known.row_solve,
            "{version}"
        );
        let buoyancy = exe.buoyancy();
        assert_eq!(
            [
                ("water loop call", buoyancy.water_call.rva),
                ("water loop", buoyancy.water.rva),
                ("body transform", buoyancy.transform.rva),
                ("part place", buoyancy.place.rva),
                ("matrix rotation", buoyancy.rotation.rva),
                ("water body call", buoyancy.find_rigid_call.rva),
                ("water densities read", buoyancy.densities_read.rva),
                ("water flags call", buoyancy.flags_call.rva),
                ("water worlds read", buoyancy.worlds_read.rva),
                ("water push call", buoyancy.queue_call.rva),
                ("flags listener read", buoyancy.listener_read.rva),
            ],
            known.buoyancy,
            "{version}"
        );
        let tree_insert = exe.tree_insert();
        assert_eq!(
            [
                ("tree insert leaf call", tree_insert.insert_leaf_call.rva),
                ("tree insert leaf", tree_insert.insert_leaf.rva),
            ],
            known.tree_insert,
            "{version}"
        );
        let sensor_keep = exe.sensor_keep();
        assert_eq!(
            [
                ("sensor sweep call", sensor_keep.sweep_call.rva),
                ("sensor sweep", sensor_keep.sweep.rva),
                ("sensor sweep step", sensor_keep.step.rva),
                ("rigid body made", sensor_keep.rigid_made.rva),
                ("collision object vtable", sensor_keep.object_vtable_lea.rva),
            ],
            known.sensor_keep,
            "{version}"
        );
        let lift_aim = exe.lift_aim();
        assert_eq!(
            [
                ("script body argument call", lift_aim.body_argument_call.rva),
                ("script body argument", lift_aim.body_argument.rva),
                ("script shape liftable", lift_aim.liftable.rva),
                ("shape flags", lift_aim.shape_flags.rva),
            ],
            known.lift_aim,
            "{version}"
        );
        let lift_place = exe.lift_place();
        assert_eq!(
            [
                ("lift place asked", lift_place.held_call.rva),
                ("lift place", lift_place.held.rva),
                ("lift place boxes meet", lift_place.boxes_meet_call.rva),
                ("lift place box turned", lift_place.box_turned.rva),
                ("creation bodies call", lift_place.collect_call.rva),
                ("creation bodies", lift_place.collect.rva),
            ],
            known.lift_place,
            "{version}"
        );
        assert_eq!(lift_place.shape_flags, lift_aim.shape_flags, "{version}");
        let ignored_touch = exe.ignored_touch();
        assert_eq!(
            [
                ("contact pair call", ignored_touch.pair_call.rva),
                ("contact pair", ignored_touch.pair.rva),
            ],
            known.ignored_touch,
            "{version}"
        );
        let cell_search = exe.cell_search();
        assert_eq!(
            [
                ("cell add call", cell_search.add_call.rva),
                ("cell add", cell_search.add.rva),
                ("cell hash", cell_search.hash.rva),
                ("cell find", cell_search.find.rva),
                ("cell push", cell_search.push.rva),
                ("cell mark", cell_search.mark.rva),
            ],
            known.cell_search,
            "{version}"
        );
        let thruster_ray = exe.thruster_ray();
        assert_eq!(
            [
                ("thruster ray call", thruster_ray.ray_call.rva),
                ("physics ray", thruster_ray.ray.rva),
                ("effect plays", thruster_ray.plays.rva),
            ],
            known.thruster_ray,
            "{version}"
        );
        let texture_mark = exe.texture_mark();
        assert_eq!(
            [
                ("texture mark lists call", texture_mark.lists_call.rva),
                ("texture mark list call", texture_mark.list_call.rva),
                ("texture mark list", texture_mark.list.rva),
                ("texture mark first call", texture_mark.first_call.rva),
                ("texture mark last call", texture_mark.last_call.rva),
                ("texture mark", texture_mark.mark.rva),
            ],
            known.texture_mark,
            "{version}"
        );
        let light_place = exe.light_place();
        assert_eq!(
            [
                ("light place first walk", light_place.first_walk_call.rva),
                ("light place last walk", light_place.last_walk_call.rva),
                ("light place walk", light_place.walk.rva),
                ("light place body", light_place.body_place.rva),
                ("light place drawn", light_place.drawn.rva),
            ],
            known.light_place,
            "{version}"
        );
        let weld_aim = exe.weld_aim();
        assert_eq!(
            [("weld aim flags call", weld_aim.flags_call.rva)],
            known.weld_aim,
            "{version}"
        );
        assert_eq!(weld_aim.shape_flags, lift_aim.shape_flags, "{version}");
        let part_cull = exe.part_cull();
        assert_eq!(
            [
                ("part cull tasks call", part_cull.tasks_call.rva),
                ("wide part cull load", part_cull.wide_load.rva),
                ("wide part cull", part_cull.wide.rva),
                ("narrow part cull load", part_cull.narrow_load.rva),
                ("narrow part cull", part_cull.narrow.rva),
            ],
            known.part_cull,
            "{version}"
        );
        let trigger_once = exe.trigger_once();
        assert_eq!(
            [
                ("compound process", trigger_once.process.rva),
                ("compound manifolds", trigger_once.manifolds.rva),
                ("trigger look", trigger_once.look.rva),
                ("triggers read", trigger_once.triggers_read.rva),
            ],
            known.trigger_once,
            "{version}"
        );
        let trigger_walk = exe.trigger_walk();
        assert_eq!(
            [
                ("compound walk", trigger_walk.walk.rva),
                ("compound walk call", trigger_walk.walk_call.rva),
                ("compound leaf function", trigger_walk.leaf.rva),
                ("compound leaf call", trigger_walk.leaf_call.rva),
                ("compound child add", trigger_walk.child_add.rva),
            ],
            known.trigger_walk,
            "{version}"
        );
        assert_eq!(
            (
                trigger_walk.convex_vtable_rva + PROCESS_SLOT * 8,
                trigger_walk.water_trigger_vtable_rva
            ),
            (
                trigger_pairs.process_slot_rva,
                trigger_pairs.water_trigger_vtable_rva
            ),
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
