//! The places Retrofit works at, grouped by the feature that needs them. Discovery (`super::discover`) fills them in
//! from the loaded exe on every start. The builds Retrofit was made against (`known`, test-only) are the oracle for
//! discovery's tests; at run time a known build only lends its name to the log.

use super::image::Identity;

mod alert;
mod backpack_none;
mod big_maps;
mod client_page;
pub mod editor_play;
mod fitted_page;
mod full_mode;
mod gender_toggle;
mod hold;
#[cfg(test)]
mod known;
mod level;
mod menu_line;
mod mods_menu;
mod mygui;
mod on_off_row;
mod page;
mod pieces;
mod popup;
mod readout;
mod readout_row;
mod size_row;
mod stack;
mod tile_builder;

pub use alert::{ALERT_TEXT_SLOT, AlertSites, HUD_ALERT_SECONDS_OFFSET, MANAGER_HUD_OFFSET};
#[cfg(test)]
pub use alert::{
    HUD_ALERT_TIMER_SLOT, PLAY_STATE_LIFTED_SLOT, PLAY_STATE_START_SLOT, PLAY_STATE_UPDATE_SLOT,
};
pub use backpack_none::{BackpackNoneSites, JAE_REL8, JE_REL8};
#[cfg(test)]
pub use big_maps::SETTINGS_DONE_LEN;
pub use big_maps::{
    BigMapsSites, CELL_METRES, EDITOR_WINDOW, ENGINE_CELLS, GAME_LIST_SLOTS, GAME_STORE_FIRST,
    GAME_STORE_LAST, GAME_STORE_LEN, JG_REL32, JL_REL32, LEVELS, MOST_CELLS, NewWorldSites,
    REGION_METRES, ReachSites, ReachTables, SCRIPT_GAVE_STATIC, SIZES, STATIC_MOST_CELLS,
    STORE_BRANCH, SizeChecks, StreamedTerrainSites, WHOLE, WHOLE_MOST_CELLS, WINDOW,
    WORLD_BUILDER_MODES, assets, editor, ground, new_world_window, settings, surface,
};
pub use client_page::ClientPageSites;
#[cfg(test)]
pub use editor_play::NEXT_STATE_SLOT;
pub use editor_play::{Bindings, CullingSites, EditorPlaySites, IconFolderSites, StateSlot};
pub use fitted_page::FittedPageSites;
pub use full_mode::FullModeSites;
#[cfg(test)]
pub use gender_toggle::{CHARACTER_GUI_BUILD_SLOT, CHARACTER_MENU_UPDATE_SLOT};
pub use gender_toggle::{GROUP_BUTTONS, GenderToggleSites, MENU_GENDER_GROUP, MENU_LOADED};
pub use hold::{BEARING, BearingLayout, HoldSites, MOTOR_UPDATE_SLOT, PISTON, PistonLayout};
pub use hold::{SET_MOTOR_VELOCITY_SLOT, SenderSites, return_rva};
#[cfg(test)]
pub use known::{DIRECTORY_MANAGER_RVA, KNOWN, KnownBuild};
pub use level::{ADVANCED_LEVELS, LevelCheck, LevelHoldSites};
#[cfg(test)]
pub use menu_line::{
    MAIN_MENU_ROOT_FIND_SLOT, RECTANGLE_COORD_OFFSET, TEXTBOX_TEXT_REGION_SLOT,
    WIDGET_RECTANGLE_OFFSET,
};
pub use menu_line::{MENU_ROOT_OFFSET, MenuLineSites, WIDGET_COORD_OFFSET};
pub use mods_menu::{
    CLICK_SLOT, DRAG_SLOT, INPUT_SLOTS, LOST_FOCUS_SLOT, MOVE_SLOT, ModsMenuSites, SET_FOCUS_SLOT,
    WHEEL_SLOT,
};
pub use mygui::{
    MyGuiSites, TEXTBOX_SET_FONT_SLOT, TEXTBOX_SET_TEXT_ALIGN_SLOT, WIDGET_INPUT_OFFSET,
    WIDGET_SET_VISIBLE_SLOT,
};
#[cfg(test)]
pub use mygui::{
    TEXTBOX_SET_COLOUR_SLOT, TEXTBOX_SET_SHADOW_COLOUR_SLOT, TEXTBOX_SET_SHADOW_SLOT,
    WIDGET_SET_ENABLED_SLOT,
};
pub use on_off_row::OnOffRowSites;
pub use page::{CallbackOffsets, PageRowSites, RowFunctionSites};
pub use pieces::{
    CATEGORY_LIST_SIZE, CATEGORY_LISTS, IMAGE_BOX_ITEM_NAME, MENU_APPLY_SLOT, MENU_CATEGORY,
    MENU_CHARACTER, NODE_RECORD, PieceIconSites, PieceLayerSites, PieceNameSites, PiecePartSites,
    PieceRedressSites, PieceSites, PieceWireSites, SKIN_ITEM_TEXTURE_NAME, WIDGET_SKIN_ITEM,
    character, item, player, player_manager,
};
#[cfg(test)]
pub use popup::MAIN_MENU_UPDATE_SLOT;
pub use popup::{OK_POPUP_SLOT, PopupSites, YES_NO_POPUP_SLOT};
pub use readout::{
    GUI_MANAGER_OFFSET, GUI_WORLDS_OFFSET, HUD_HIDDEN_OFFSET, HUD_ROOT_OFFSET,
    PHYSICS_LEVEL_OFFSET, PLAY_STATE_GUI_OFFSET, ReadoutSites, StripSites, WORLD_LIST_OFFSET,
    WORLD_NODE_WORLD_OFFSET, WORLD_PHYSICS_OFFSET,
};
#[cfg(test)]
pub use readout::{
    HUD_BUILD_SLOT, PLAY_STATE_GUI_SLOT, TEXTBOX_TEXT_SIZE_SLOT, WIDGET_PROPERTY_SLOT,
};
pub use readout_row::{
    DROPDOWN_CALLBACK, DROPDOWN_ROW_SIZE, HOLDER_SIZE, HOLDER_VALUE_OFFSET, ReadoutRowSites,
};
#[cfg(test)]
pub use size_row::EDIT_BOX_GET_CAPTION_SLOT;
pub use size_row::{
    ROW_ALIGN, ROW_HEIGHT, ROW_LEFT, ROW_STEP, ROW_TOP, ROW_WIDTH, SizeRowSites, rows,
};
pub use stack::{
    BodyIndexSites, BodyVtable, BuoyancySites, CellSearchSites, IgnoredTouchSites,
    ImpulseQueueSites, LiftAimSites, LiftPlaceSites, LightPlaceSites, ManifoldSites, PartCullSites,
    RowSolveSites, SensorKeepSites, TextureMarkSites, ThrusterRaySites, TreeInsertSites,
    TreePairSites, TriggerContactSites, TriggerOnceSites, TriggerPairSites, TriggerWalkSites,
    WeldAimSites,
};
#[cfg(test)]
pub use tile_builder::TILE_EDITOR_LOAD_SLOT;
pub use tile_builder::{
    NEW_TILE_GUI_WINDOW, NewTileSites, TileEditorSites, TilePlaySites, new_tile_window, tile,
    tile_editor, tile_editor_state,
};

/// The builds Retrofit was made against, keyed by their PE headers, with the name the log gives each.
const NAMES: [(Identity, &str); 1] = [(
    Identity {
        time_date_stamp: 0x6b21_7278,
        size_of_image: 0x01c5_9000,
    },
    "1.1.0.915",
)];

/// Code Retrofit may patch, jump to or run: its RVA and the bytes it copies or patches there (empty where only the
/// address is needed), read from the loaded exe before anything is patched.
#[derive(Debug, PartialEq, Eq)]
pub struct Site {
    pub rva: u32,
    pub bytes: Vec<u8>,
}

const CALL_REL32: u8 = 0xe8;

impl Site {
    /// Where the site, a `mov r64, [rip + disp32]`, reads its qword from; `None` for any other bytes.
    pub fn qword_read_target(&self) -> Option<u32> {
        self.rip_target(0x8b)
    }

    /// Where the site, a `mov r32, [rip + disp32]` of eax..edi, reads its dword from; `None` for any other bytes.
    pub fn dword_read_target(&self) -> Option<u32> {
        let [op, modrm, d0, d1, d2, d3] = self.bytes[..] else {
            return None;
        };
        if op != 0x8b || modrm & 0xc7 != 0x05 {
            return None;
        }
        self.past_end([d0, d1, d2, d3])
    }

    /// The qword the site, a `cmp [rip + disp32], r64`, compares; `None` for any other bytes.
    pub fn qword_compare_target(&self) -> Option<u32> {
        self.rip_target(0x39)
    }

    /// Where the site, a `mov [rip + disp32], r64`, stores its qword; `None` for any other bytes.
    pub fn qword_store_target(&self) -> Option<u32> {
        self.rip_target(0x89)
    }

    /// The address the site, a `lea r64, [rip + disp32]`, takes; `None` for any other bytes.
    pub fn lea_target(&self) -> Option<u32> {
        self.rip_target(0x8d)
    }

    /// What the site, a `call rel32`, calls; `None` for any other bytes.
    pub fn call_target(&self) -> Option<u32> {
        let [CALL_REL32, d0, d1, d2, d3] = self.bytes[..] else {
            return None;
        };
        self.past_end([d0, d1, d2, d3])
    }

    // The site's end plus `displacement`. A site ends with the instruction whose displacement this is.
    fn past_end(&self, displacement: [u8; 4]) -> Option<u32> {
        let end = self.rva.checked_add(self.bytes.len() as u32)?;
        end.checked_add_signed(i32::from_le_bytes(displacement))
    }

    // The RIP-relative address of a `REX.W <opcode> r64, [rip + disp32]`: a mov's qword, a lea's target, a cmp's qword.
    fn rip_target(&self, opcode: u8) -> Option<u32> {
        // REX.W (with R for r8-r15), the opcode, and a ModRM of mod 00, r/m 101: RIP-relative.
        let [rex, op, modrm, d0, d1, d2, d3] = self.bytes[..] else {
            return None;
        };
        if op != opcode || rex & !0x04 != 0x48 || modrm & 0xc7 != 0x05 {
            return None;
        }
        self.past_end([d0, d1, d2, d3])
    }
}

/// The name of the known build with these headers, if it is one.
pub fn name_of(identity: Identity) -> Option<&'static str> {
    NAMES
        .iter()
        .find(|(known, _)| *known == identity)
        .map(|(_, name)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_known_build_is_named_by_its_headers() {
        assert_eq!(NAMES.len(), KNOWN.len(), "one name per known build");
        for build in KNOWN {
            assert_eq!(name_of(build.identity), Some(build.version));
        }
    }

    // Made-up displacements: the game's own bytes stay out of the repository, and the stored-exe tests read the real
    // instructions in each build.
    #[test]
    fn a_qword_read_points_past_its_end_by_its_displacement() {
        let read = |bytes: &[u8]| Site {
            rva: 0x1000,
            bytes: bytes.to_vec(),
        };
        // mov rsi / mov rax / mov r9, [rip + disp32].
        for bytes in [
            [0x48, 0x8b, 0x35, 0x00, 0x20, 0x00, 0x00],
            [0x48, 0x8b, 0x05, 0x00, 0x20, 0x00, 0x00],
            [0x4c, 0x8b, 0x0d, 0x00, 0x20, 0x00, 0x00],
        ] {
            assert_eq!(read(&bytes).qword_read_target(), Some(0x3007), "{bytes:x?}");
        }
        assert_eq!(
            read(&[0x48, 0x8b, 0x35, 0xfe, 0xff, 0xff, 0xff]).qword_read_target(),
            Some(0x1005)
        );
        for (bytes, what) in [
            ([0x8b, 0x8b, 0x35, 0x00, 0x20, 0x00, 0x00], "no REX"),
            ([0x40, 0x8b, 0x35, 0x00, 0x20, 0x00, 0x00], "a 32-bit read"),
            (
                [0x49, 0x8b, 0x35, 0x00, 0x20, 0x00, 0x00],
                "REX.B, which no compiler sets on a RIP-relative read",
            ),
            ([0x48, 0x89, 0x35, 0x00, 0x20, 0x00, 0x00], "a store"),
            (
                [0x48, 0x8d, 0x35, 0x00, 0x20, 0x00, 0x00],
                "an address, not a read",
            ),
            ([0x48, 0x8b, 0x75, 0x00, 0x20, 0x00, 0x00], "[rbp + disp8]"),
            (
                [0x48, 0x8b, 0x34, 0x25, 0x00, 0x20, 0x00],
                "an absolute address",
            ),
        ] {
            assert_eq!(read(&bytes).qword_read_target(), None, "{what}");
        }
        assert_eq!(read(&[0x48, 0x8b, 0x35]).qword_read_target(), None);
        let before_zero = Site {
            rva: 0,
            bytes: vec![0x48, 0x8b, 0x35, 0xf0, 0xff, 0xff, 0xff],
        };
        assert_eq!(before_zero.qword_read_target(), None);
    }

    #[test]
    fn a_qword_store_points_past_its_end_by_its_displacement_and_a_read_is_no_store() {
        let site = |bytes: [u8; 7]| Site {
            rva: 0x1000,
            bytes: bytes.to_vec(),
        };
        // mov [rip + disp32], rax / r10.
        for bytes in [
            [0x48, 0x89, 0x05, 0x00, 0x20, 0x00, 0x00],
            [0x4c, 0x89, 0x15, 0x00, 0x20, 0x00, 0x00],
        ] {
            assert_eq!(site(bytes).qword_store_target(), Some(0x3007), "{bytes:x?}");
            assert_eq!(site(bytes).qword_read_target(), None, "{bytes:x?}");
        }
        let read = site([0x48, 0x8b, 0x05, 0x00, 0x20, 0x00, 0x00]);
        assert_eq!(read.qword_store_target(), None);
        assert_eq!(
            site([0x48, 0x89, 0x45, 0x00, 0x20, 0x00, 0x00]).qword_store_target(),
            None,
            "[rbp + disp8]"
        );
    }

    #[test]
    fn known_builds_differ_in_headers_and_name() {
        for (at, build) in KNOWN.iter().enumerate() {
            for other in &KNOWN[at + 1..] {
                assert_ne!(build.identity, other.identity);
                assert_ne!(build.version, other.version);
            }
        }
    }

    #[test]
    fn a_stamp_or_size_off_by_anything_has_no_name() {
        // A stamp and a size from two different builds.
        assert!(
            name_of(Identity {
                time_date_stamp: 0x6aed_d96a,
                size_of_image: 0x01c2_c000
            })
            .is_none()
        );
        assert!(
            name_of(Identity {
                time_date_stamp: 0x6af7_3895,
                size_of_image: 0x01c2_d000
            })
            .is_none()
        );
    }
}
