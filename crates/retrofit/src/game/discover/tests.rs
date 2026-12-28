mod function_table;
mod interface;
mod known;
mod maps;
mod optimization;
mod options;
mod outfit;
mod source;
mod table;

use std::collections::HashSet;
use std::path::Path;
use std::process::Command;

use iced_x86::{Decoder, DecoderOptions, OpKind};

use super::features::sender_slots;
use super::generate::inside;
use super::model::{Function, Route};
use super::pdata::FunctionTable;
use super::reference::{ALL, FUNCTIONS, TICK_COUNTERS, function, place};
use super::routes::{CALL, JUMP, rel32};
use super::*;
use crate::game::build::{
    AlertSites, DIRECTORY_MANAGER_RVA, DROPDOWN_CALLBACK, DROPDOWN_ROW_SIZE, GUI_MANAGER_OFFSET,
    GUI_WORLDS_OFFSET, HOLDER_SIZE, HOLDER_VALUE_OFFSET, HUD_HIDDEN_OFFSET, HUD_ROOT_OFFSET, KNOWN,
    KnownBuild, MANAGER_HUD_OFFSET, MENU_ROOT_OFFSET, MOTOR_UPDATE_SLOT, PHYSICS_LEVEL_OFFSET,
    PLAY_STATE_GUI_OFFSET, PopupSites, RECTANGLE_COORD_OFFSET, SET_MOTOR_VELOCITY_SLOT, Site,
    StripSites, WIDGET_RECTANGLE_OFFSET, WORLD_LIST_OFFSET, WORLD_NODE_WORLD_OFFSET,
    WORLD_PHYSICS_OFFSET,
};
use crate::game::bullet::convex::{MANIFOLDS_SLOT, PROCESS_SLOT};
use crate::game::bullet::islands::{
    ADD_MANIFOLDS_SLOT, MANIFOLD_BY_INDEX_SLOT, MANIFOLD_POINTER_SLOT, NEEDS_RESPONSE_SLOT,
    NUM_MANIFOLDS_SLOT,
};
use crate::game::rtti;
use crate::game::stored_exe::{StoredExe, stored};
use crate::game::test_image::{DATA, RDATA, SIZE, TEXT, TestImage};

fn route_source(route: &Route) -> Option<usize> {
    match *route {
        Route::SingleCallerOf { function, .. }
        | Route::CallIn { function, .. }
        | Route::JumpIn { function, .. }
        | Route::LeaIn { function, .. }
        | Route::HeldSlot { function, .. } => Some(function),
        Route::RttiSlot { .. } | Route::ByHash => None,
    }
}

fn rtti_route(at: usize) -> (&'static str, u32) {
    match FUNCTIONS[at].route {
        Route::RttiSlot { class, slot } => (class, slot),
        ref other => panic!("{} is reached by {other:?}", FUNCTIONS[at].name),
    }
}

// The vtable whose slot `slot_rva` the function's route reads.
fn vtable_of(function: usize, slot_rva: u32) -> u32 {
    slot_rva - rtti_route(function).1 * rtti::SLOT_SIZE
}

#[test]
fn a_rip_relative_lea_gives_the_address_it_loads_and_any_other_instruction_none() {
    let mut test = TestImage::new();
    // lea rcx, [rip+0x10]: 7 bytes, so it loads the address 0x17 bytes past itself.
    test.put(TEXT, &[0x48, 0x8d, 0x0d, 0x10, 0, 0, 0]);
    // lea r9, [rip-0x20], its register extended by REX.R.
    test.put(TEXT + 0x40, &[0x4c, 0x8d, 0x0d, 0xe0, 0xff, 0xff, 0xff]);
    // lea rcx, [rax+0x10]: no RIP-relative operand.
    test.put(TEXT + 0x60, &[0x48, 0x8d, 0x48, 0x10, 0, 0, 0]);
    // lea rcx, [rbp+0x10]: rm 101 as in a RIP-relative operand, but with a displacement byte (mod 01), so rbp's.
    test.put(TEXT + 0xa0, &[0x48, 0x8d, 0x4d, 0x10, 0, 0, 0]);
    // lea ecx, [rip+0x10]: a 32-bit address, which no function pointer is.
    test.put(TEXT + 0x70, &[0x40, 0x8d, 0x0d, 0x10, 0, 0, 0]);
    // A call where the lea was.
    test.put(TEXT + 0x80, &[0xe8, 0x10, 0, 0, 0, 0, 0]);
    // lea rcx, [rip+0x7fff0000]: 2 GB on, outside the image.
    test.put(TEXT + 0x90, &[0x48, 0x8d, 0x0d, 0, 0, 0xff, 0x7f]);
    let image = test.image();
    assert_eq!(routes::lea(&image, TEXT), Ok(TEXT + 0x17));
    assert_eq!(routes::lea(&image, TEXT + 0x40), Ok(TEXT + 0x27));
    for site in [TEXT + 0x60, TEXT + 0x70, TEXT + 0x80, TEXT + 0xa0] {
        assert_eq!(routes::lea(&image, site), Err(Why::NoLea(site)));
    }
    let site = TEXT + 0x90;
    let target = test.base() + u64::from(site) + 7 + 0x7fff_0000;
    assert_eq!(routes::lea(&image, site), Err(Why::LeaOut { site, target }));
}

#[test]
fn each_reason_says_what_is_missing_and_why() {
    let missing = |why| Missing { what: "f", why }.to_string();
    assert_eq!(
        missing(Why::NoFunctionTable),
        "the exe has no readable function table (.pdata)"
    );
    assert_eq!(
        missing(Why::Vtable(rtti::VtableError::NoLocator)),
        "f: its class's vtable was not found: no type information names the class"
    );
    assert_eq!(
        missing(Why::SlotHolds(0x7ff8_0000_1000)),
        "f: its vtable slot holds 0x7ff800001000, outside the exe (another module hooked it)"
    );
    assert_eq!(
        missing(Why::BranchOut {
            site: 0x50,
            target: 0x7ff8_0000_2000
        }),
        "f: the call or jump at RVA 0x50 leads to 0x7ff800002000, outside the exe (another module hooked it)"
    );
    assert_eq!(
        missing(Why::Unheld(function::ADD_MANIFOLDS)),
        format!(
            "f: no vtable slot holds {}, through which its vtable is found (another module hooked that slot, or a \
             game update changed it)",
            FUNCTIONS[function::ADD_MANIFOLDS].name
        )
    );
    assert_eq!(
        missing(Why::Candidates(0)),
        "f is not in the exe as the reference build has it (another mod patched it, or a game update changed it)"
    );
    assert_eq!(missing(Why::Candidates(2)), "f: 2 candidates, not one");
    assert_eq!(
        missing(Why::NoBranch(0x10)),
        "f: no rel32 call or jump at RVA 0x10"
    );
    assert_eq!(
        missing(Why::LeaOut {
            site: 0x60,
            target: 0x7ff8_0000_3000
        }),
        "f: the address loaded at RVA 0x60 is 0x7ff800003000, outside the exe (another module patched it)"
    );
    assert_eq!(
        missing(Why::NoLea(0x70)),
        "f: no RIP-relative address load at RVA 0x70"
    );
    assert_eq!(
        missing(Why::Unreadable(0x20)),
        "f: RVA 0x20 is not readable"
    );
    assert_eq!(
        missing(Why::Changed(0x30)),
        "f at RVA 0x30 is not the reference build's (another mod patched it, or a game update changed it)"
    );
    assert_eq!(
        missing(Why::Misplaced(0x40)),
        "f at RVA 0x40 is not where it can be"
    );
    assert_eq!(
        missing(Why::Needs(function::ACTIVATE)),
        format!("f needs {}", FUNCTIONS[function::ACTIVATE].name)
    );
}

#[test]
fn only_a_changed_activate_is_what_the_standalone_hold_leaves() {
    let activate = FUNCTIONS[function::ACTIVATE].name;
    let other = FUNCTIONS[function::HINGE_ANGLE].name;
    let missing = |what, why| Missing { what, why };
    assert!(missing(activate, Why::Changed(0x10)).activate_changed());
    assert!(!missing(activate, Why::Candidates(0)).activate_changed());
    assert!(!missing(other, Why::Changed(0x10)).activate_changed());
}

#[test]
fn an_exe_without_a_function_table_gives_no_feature_and_says_why() {
    let image = TestImage::new();
    let found = discover(&image.image());
    assert_eq!((found.accepted, found.functions), (0, FUNCTIONS.len()));
    let none = Why::NoFunctionTable;
    assert_eq!(found.solver, missing(name(function::SOLVE_MLCP), none));
    assert_eq!(
        found.full_mode,
        missing(name(function::COPY_LOWER_TO_UPPER), none)
    );
    assert_eq!(found.hold, missing(name(function::ACTIVATE), none));
    assert_eq!(
        found.senders,
        missing(name(function::BEARING_SET_MOTOR_VELOCITY), none)
    );
    assert_eq!(
        found.manifolds,
        missing(name(function::ADD_MANIFOLDS), none)
    );
    assert_eq!(
        found.tree_pairs,
        missing(name(function::TREE_TRAVERSAL), none)
    );
    assert_eq!(
        found.trigger_contacts,
        missing(name(function::PHYSICS_INIT), none)
    );
    assert_eq!(
        found.trigger_pairs,
        missing(name(function::CONVEX_MANIFOLDS), none)
    );
    assert_eq!(found.body_index, missing(name(function::BODY_LOOKUP), none));
    assert_eq!(
        found.impulse_queue,
        missing(name(function::IMPULSE_MOVE), none)
    );
    assert_eq!(found.row_solve, missing(name(function::ROW_SETUP), none));
    assert_eq!(found.buoyancy, missing(name(function::WATER_TICK), none));
    assert_eq!(
        found.part_cull,
        missing(name(function::CULL_WIDE_PARTS), none)
    );
    assert_eq!(
        found.trigger_once,
        missing(name(function::CONTACT_PROCESSED), none)
    );
    assert_eq!(
        found.tree_insert,
        missing(name(function::TREE_INSERT), none)
    );
    assert_eq!(
        found.sensor_keep,
        missing(name(function::PROXY_CREATE), none)
    );
    assert_eq!(
        found.lift_aim,
        missing(name(function::SHAPE_ARGUMENT), none)
    );
    assert_eq!(
        found.lift_place,
        missing(name(function::BODIES_FREED), none)
    );
    assert_eq!(
        found.ignored_touch,
        missing(name(function::CONTACT_VISIT), none)
    );
    assert_eq!(
        found.cell_search,
        missing(name(function::SHAPE_CELLS), none)
    );
    assert_eq!(
        found.thruster_ray,
        missing(name(function::THRUSTER_STEP), none)
    );
    assert_eq!(found.texture_mark, missing(name(function::MESH_MARK), none));
    assert_eq!(found.light_place, missing(name(function::PART_BODY), none));
    assert_eq!(found.weld_aim, missing(name(function::SHAPE_BODY), none));
    assert_eq!(
        found.trigger_walk,
        missing(name(function::TREE_INSERT), none)
    );
    assert_eq!(
        found.level_hold,
        missing(name(function::PHYSICS_STEP), none)
    );
    assert_eq!(
        found.page_rows,
        missing(name(function::GAMEPLAY_OPTIONS_BUILD), none)
    );
    assert_eq!(
        found.display_page,
        missing(name(function::DISPLAY_OPTIONS_BUILD), none)
    );
    assert_eq!(
        found.client_page,
        missing(name(function::PAUSE_MENU_MAKE), none)
    );
    assert_eq!(
        found.on_off_row,
        missing(name(function::ON_OFF_REFRESH), none)
    );
    assert_eq!(found.popup, missing(name(function::MAIN_MENU_UPDATE), none));
    assert_eq!(
        found.alert,
        missing(name(function::PLAY_STATE_UPDATE), none)
    );
    assert_eq!(found.readout, missing(name(function::PLAY_STATE_GUI), none));
    assert_eq!(
        found.readout_row,
        missing(name(function::DROPDOWN_FACTORY), none)
    );
    assert_eq!(
        found.menu_line,
        missing(name(function::MAIN_MENU_UPDATE), none)
    );
    assert_eq!(
        found.mods_menu,
        missing(name(function::MAIN_MENU_UPDATE), none)
    );
    assert_eq!(
        found.backpack_none,
        missing(name(function::ITEMS_FOR_CATEGORY), none)
    );
    assert_eq!(
        found.gender_toggle,
        missing(name(function::CHARACTER_MENU_UPDATE), none)
    );
    assert_eq!(
        found.pieces,
        missing(name(function::CUSTOMIZATION_INIT), none)
    );
    assert_eq!(
        found.piece_icons,
        missing(name(function::TILE_DRAW_SETUP), none)
    );
    assert_eq!(
        found.piece_wire,
        missing(name(function::CHARACTER_SAVE), none)
    );
    assert_eq!(
        found.piece_layers,
        missing(name(function::TILE_DRAW_SETUP), none)
    );
    assert_eq!(
        found.piece_names,
        missing(name(function::DESCRIPTIONS_INIT), none)
    );
    assert_eq!(
        found.piece_parts,
        missing(name(function::CHARACTER_PART_LOAD_ADD), none)
    );
    assert_eq!(
        found.piece_redress,
        missing(name(function::WORLD_UPDATE), none)
    );
    assert_eq!(
        found.big_maps,
        missing(name(function::WORLD_EDITOR_UPDATE), none)
    );
    assert_eq!(
        found.streamed_terrain,
        missing(name(function::WORLD_SETTINGS_BUILD), none)
    );
    assert_eq!(
        found.editor_play,
        missing(name(function::WORLD_BUILDER_NEXT), none)
    );
    assert_eq!(
        found.tile_editor,
        missing(name(function::TILE_EDITOR_NEXT), none)
    );
}

// Mutation tests: one change to a fresh mapping of a stored exe must turn off exactly the expected features, each
// with its reason, while every other feature keeps the places the unchanged exe gives.
type Writes = Vec<(u32, Vec<u8>)>;

fn mutant(exe: &StoredExe, change: impl FnOnce(&Image) -> Writes) -> Discovery {
    let mut mapped = exe.map_again();
    let writes = change(&Image::over(&mapped));
    for (rva, bytes) in writes {
        let at = rva as usize;
        mapped[at..at + bytes.len()].copy_from_slice(&bytes);
    }
    discover(&Image::over(&mapped))
}

// The features whose places differ between two discoveries.
fn changed(original: &Discovery, mutant: &Discovery) -> Vec<&'static str> {
    [
        ("solver", mutant.solver == original.solver),
        ("full mode", mutant.full_mode == original.full_mode),
        ("hold", mutant.hold == original.hold),
        ("senders", mutant.senders == original.senders),
        ("manifolds", mutant.manifolds == original.manifolds),
        ("tree pairs", mutant.tree_pairs == original.tree_pairs),
        (
            "trigger contacts",
            mutant.trigger_contacts == original.trigger_contacts,
        ),
        (
            "trigger pairs",
            mutant.trigger_pairs == original.trigger_pairs,
        ),
        ("body index", mutant.body_index == original.body_index),
        (
            "impulse queue",
            mutant.impulse_queue == original.impulse_queue,
        ),
        ("trigger walk", mutant.trigger_walk == original.trigger_walk),
        ("trigger once", mutant.trigger_once == original.trigger_once),
        ("part cull", mutant.part_cull == original.part_cull),
        ("buoyancy", mutant.buoyancy == original.buoyancy),
        ("tree insert", mutant.tree_insert == original.tree_insert),
        ("sensor keep", mutant.sensor_keep == original.sensor_keep),
        ("lift aim", mutant.lift_aim == original.lift_aim),
        ("lift place", mutant.lift_place == original.lift_place),
        (
            "ignored touch",
            mutant.ignored_touch == original.ignored_touch,
        ),
        ("cell search", mutant.cell_search == original.cell_search),
        ("thruster ray", mutant.thruster_ray == original.thruster_ray),
        ("texture mark", mutant.texture_mark == original.texture_mark),
        ("light place", mutant.light_place == original.light_place),
        ("weld aim", mutant.weld_aim == original.weld_aim),
        ("row solve", mutant.row_solve == original.row_solve),
        ("level hold", mutant.level_hold == original.level_hold),
        ("page rows", mutant.page_rows == original.page_rows),
        ("display page", mutant.display_page == original.display_page),
        ("client page", mutant.client_page == original.client_page),
        ("On/Off row", mutant.on_off_row == original.on_off_row),
        ("popup", mutant.popup == original.popup),
        ("alert", mutant.alert == original.alert),
        ("readout", mutant.readout == original.readout),
        ("readout row", mutant.readout_row == original.readout_row),
        ("menu line", mutant.menu_line == original.menu_line),
        ("MODS menu", mutant.mods_menu == original.mods_menu),
        (
            "backpack none",
            mutant.backpack_none == original.backpack_none,
        ),
        (
            "gender toggle",
            mutant.gender_toggle == original.gender_toggle,
        ),
        ("outfit pieces", mutant.pieces == original.pieces),
        ("outfit icons", mutant.piece_icons == original.piece_icons),
        ("outfit wire", mutant.piece_wire == original.piece_wire),
        (
            "outfit layers",
            mutant.piece_layers == original.piece_layers,
        ),
        ("outfit names", mutant.piece_names == original.piece_names),
        ("outfit parts", mutant.piece_parts == original.piece_parts),
        (
            "outfit redress",
            mutant.piece_redress == original.piece_redress,
        ),
        ("big maps", mutant.big_maps == original.big_maps),
        (
            "streamed terrain",
            mutant.streamed_terrain == original.streamed_terrain,
        ),
        ("editor play", mutant.editor_play == original.editor_play),
        ("tile editor", mutant.tile_editor == original.tile_editor),
    ]
    .into_iter()
    .filter(|&(_, same)| !same)
    .map(|(name, _)| name)
    .collect()
}

fn missing<T>(what: &'static str, why: Why) -> Result<T, Missing> {
    Err(Missing { what, why })
}

fn name(at: usize) -> &'static str {
    FUNCTIONS[at].name
}

// Editor Play keeps working with the game's own Play icon; only its icon folder is lost.
fn assert_icon_folder_alone_lost(exe: &StoredExe, found: &Discovery) {
    let play = found.editor_play.as_ref().expect("editor play runs on");
    assert!(play.icon_folder.is_err(), "{}", exe.version);
    let original = exe.editor_play();
    let without_folder = |sites: &EditorPlaySites| {
        sites
            .sites()
            .into_iter()
            .filter(|(name, _)| {
                !matches!(*name, "mod folder directories read" | "content register")
            })
            .map(|(name, site)| (name, site.rva))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        without_folder(play),
        without_folder(original),
        "{}",
        exe.version
    );
}

// The readout `found` is the stored exe's but for the physics level, which it no longer reads.
fn assert_without_the_level(exe: &StoredExe, found: Result<ReadoutSites, Missing>) {
    let found = found.expect("the readout runs on without the level");
    assert!(!found.reads_level, "{}", exe.version);
    assert_eq!(
        &ReadoutSites {
            reads_level: true,
            ..found
        },
        exe.readout(),
        "{}",
        exe.version
    );
}

// An instruction with a constant a hook relies on: `prefix`, then the constant's first `width` bytes.
fn with_constant(prefix: &[u8], constant: usize, width: usize) -> Vec<u8> {
    let mut needle = prefix.to_vec();
    needle.extend_from_slice(&constant.to_le_bytes()[..width]);
    needle
}

// Maps `exe` afresh with byte `at` of `function`'s instruction `needle` (`with_constant`) raised by 8, and returns the
// discovery and the function's root. The instruction must occur once in the function's code; with that byte changed
// the function no longer matches the reference.
fn change_constant(exe: &StoredExe, function: usize, needle: &[u8], at: usize) -> (Discovery, u32) {
    let accepted = routes::find_all(&exe.image())[function].expect("the function");
    let ranges = FUNCTIONS[function].ranges;
    let found = mutant(exe, |image| {
        let hits: Vec<u32> = ranges
            .iter()
            .flat_map(|&(offset, len)| {
                let code: Vec<u8> = image
                    .read_array(accepted.root + offset, len as usize)
                    .expect("its code");
                code.windows(needle.len())
                    .enumerate()
                    .filter(|(_, window)| *window == needle)
                    .map(|(position, _)| offset + position as u32)
                    .collect::<Vec<_>>()
            })
            .collect();
        let [hit] = hits[..] else {
            panic!(
                "{}: {needle:x?} {} times in {}",
                exe.version,
                hits.len(),
                name(function)
            );
        };
        let byte = needle[at].wrapping_add(8);
        vec![(accepted.root + hit + at as u32, vec![byte])]
    });
    (found, accepted.root)
}

// Each case is a function, an instruction holding a constant (`with_constant`), the byte of it to raise by 8, and how
// many functions are lost (those reached through the function are lost with it). With the constant changed
// (`change_constant`), `feature` alone must turn off, for the reason `missing_of` reads from the discovery.
fn change_each_constant(
    cases: Vec<(usize, Vec<u8>, usize, usize)>,
    feature: &'static str,
    missing_of: fn(&Discovery) -> Option<&Missing>,
) {
    for (function, needle, at, lost) in cases {
        for exe in stored() {
            let (found, root) = change_constant(exe, function, &needle, at);
            assert_eq!(
                changed(&exe.discovery, &found),
                [feature],
                "{} {}",
                exe.version,
                name(function)
            );
            assert_eq!(
                missing_of(&found),
                Some(&Missing {
                    what: name(function),
                    why: Why::Changed(root)
                })
            );
            assert_eq!(found.accepted, FUNCTIONS.len() - lost, "{}", name(function));
        }
    }
}
