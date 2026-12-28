use super::*;

/// Every key of the shipped `retrofit.ini`, plus `update_source`, which the shipped file leaves out: where the updater
/// looks is a testing setting.
fn keys() -> Vec<&'static str> {
    include_str!("../../../../package/retrofit.ini")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| Some(line.split_once('=')?.0))
        .chain(["update_source"])
        .collect()
}

/// The settings outside every part: the module's own switch, the part keys, the readout and the updater.
const NO_PART: [&str; 7] = [
    "enabled",
    "optimization",
    "outfit",
    "maps",
    "performance_readout",
    "auto_update",
    "update_source",
];

#[test]
fn every_setting_belongs_to_one_part_or_to_none_on_purpose() {
    let keys = keys();
    for &key in &keys {
        let parts: Vec<Part> = Part::ALL
            .into_iter()
            .filter(|part| part.settings().contains(&key))
            .collect();
        if NO_PART.contains(&key) {
            assert_eq!(parts, [], "{key} is in no part");
        } else {
            assert_eq!(parts.len(), 1, "{key} is in exactly one part: {parts:?}");
        }
    }
    for part in Part::ALL {
        for setting in part.settings() {
            assert!(
                keys.contains(setting),
                "{part:?} holds {setting}, which the file takes"
            );
        }
    }
}

#[test]
fn each_part_has_its_own_key_and_the_file_takes_it() {
    let keys = keys();
    for part in Part::ALL {
        assert!(keys.contains(&part.key()), "{part:?}'s key");
        let others = Part::ALL.into_iter().filter(|&other| other != part);
        assert!(others.into_iter().all(|other| other.key() != part.key()));
    }
}

#[test]
fn the_optimizations_are_what_the_speed_up_option_leaves_out_and_the_physics_level() {
    // `startup::no_speed_ups_line` names all of these except the physics level, which only the part switches off.
    let mut settings = Part::Optimization.settings().to_vec();
    settings.sort_unstable();
    assert_eq!(
        settings,
        [
            "body",
            "body_index",
            "buoyancy",
            "cell_search",
            "hold",
            "ignored_touch",
            "impulse_queue",
            "lift_aim",
            "lift_place",
            "light_place",
            "lua_jit",
            "manifolds",
            "mode",
            "part_cull",
            "physics_level",
            "row_solve",
            "sensor_keep",
            "split",
            "texture_mark",
            "thruster_ray",
            "tree_insert",
            "tree_pairs",
            "trigger_contacts",
            "trigger_once",
            "trigger_pairs",
            "trigger_walk",
            "weld_aim",
        ]
    );
}

#[test]
fn the_off_line_names_the_key_and_what_stays_out() {
    assert_eq!(
        Part::Outfit.off_line("retrofit.ini"),
        "outfit: off (outfit=0 in retrofit.ini): community_skins, seen_skins, gender_toggle, backpack_none stay out"
    );
}
