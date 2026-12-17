//! The map features' places: big maps, the editors' size windows and Play from each editor.

use super::{DWORD_LEN, POINTER_LEN, Places};
use crate::game::build::{
    BigMapsSites, Bindings, CullingSites, EditorPlaySites, IconFolderSites, NewTileSites,
    NewWorldSites, ReachSites, SizeRowSites, StateSlot, StreamedTerrainSites, TileEditorSites,
    TilePlaySites,
};
use crate::game::discover::model::Place;
use crate::game::discover::reference::{FUNCTIONS, function, place};
use crate::game::discover::{Missing, Why};

const WORLD_EDITOR_NAME: &str = "the world editor's instance";
const CONTENT_MANAGER_NAME: &str = "the content manager's instance";
const DIRECTORY_MANAGER_NAME: &str = "the DirectoryManager's instance";
const CULLING_ID_NAME: &str = "the render culling's entity id";
const ENTITY_REGISTRY_NAME: &str = "the entity registry's instance";

impl Places<'_> {
    // Retrofit never calls the surface's finish, the world open or the two windows; their digests pin the offsets the
    // centre hook reads and writes (`build::big_maps`).
    pub(super) fn big_maps(&self) -> Result<BigMapsSites, Missing> {
        let editor_read = self.site(place::WORLD_EDITOR_READ)?;
        let editor_instance_rva = self.instance(&editor_read, WORLD_EDITOR_NAME)?;
        Ok(BigMapsSites {
            centre_call: self.call_to(
                place::WORLD_EDITOR_CENTRE_CALL,
                function::SURFACE_SET_CENTRE,
            )?,
            set_centre: self.site(place::SURFACE_SET_CENTRE)?,
            editor_read,
            editor_instance_rva,
            surface_finish: self.site(place::SURFACE_FINISH)?,
            world_open: self.site(place::WORLD_EDITOR_OPEN)?,
            ground_window: self.site(place::GROUND_WINDOW)?,
            assets_window: self.site(place::ASSETS_WINDOW)?,
            size_checks: self.site(place::WORLD_SIZE_CHECKS)?,
            reach: self.reach(),
            new_world: self.new_world(),
        })
    }

    fn reach(&self) -> Result<ReachSites, Missing> {
        Ok(ReachSites {
            regions_load: self.site(place::GROUND_REGIONS_LOAD)?,
            list_store: self.site(place::GROUND_LIST_STORE)?,
            list_sort: self.site(place::GROUND_LIST_SORT)?,
            list_walk: self.site(place::GROUND_LIST_WALK)?,
            list_release: self.site(place::GROUND_LIST_RELEASE)?,
            radii_read: self.site(place::ASSETS_RADII_READ)?,
            cells_read: self.site(place::ASSETS_CELLS_READ)?,
            windows_call: self
                .call_to(place::SURFACE_WINDOWS_ASSETS_CALL, function::ASSETS_WINDOW)?,
            centre_now_call: self.call_to(
                place::SURFACE_CENTRE_NOW_ASSETS_CALL,
                function::ASSETS_WINDOW,
            )?,
        })
    }

    // Two reads in the world settings builder, each of a global in .data: the game mode (a dword) and the qword its
    // done check compares. The builder's digest pins the settings and frame offsets the stub reads
    // (`build::big_maps::streamed`).
    pub(super) fn streamed(&self) -> Result<StreamedTerrainSites, Missing> {
        let sites = StreamedTerrainSites {
            mode_read: self.site(place::WORLD_SETTINGS_MODE_READ)?,
            settings_done: self.site(place::WORLD_SETTINGS_DONE)?,
        };
        let what = FUNCTIONS[function::WORLD_SETTINGS_BUILD].name;
        for (read, target, width) in [
            (&sites.mode_read, sites.mode_rva(), 4),
            (&sites.settings_done, sites.settings_done_rva(), POINTER_LEN),
        ] {
            let target = target.ok_or(Missing {
                what,
                why: Why::Changed(read.rva),
            })?;
            self.inside(".data", target, width, width, what)?;
        }
        Ok(sites)
    }

    // What the editors' size windows build their row of side lengths with, and read it back with.
    fn size_row(&self) -> Result<SizeRowSites, Missing> {
        let widget = self.slot(function::WIDGET_PROPERTY)?;
        Ok(SizeRowSites {
            grow_buttons: self.site(place::NEW_WORLD_BUTTONS_GROW)?,
            client: self.site(place::WIDGET_CLIENT)?,
            edit_box_vtable_rva: self.edit_box_vtable()?,
            edit_caption: self.site(place::EDIT_BOX_GET_CAPTION)?,
            widget_vtable_rva: widget.vtable,
            set_colour: self.site(place::WIDGET_SET_COLOUR)?,
            mygui: self.mygui()?,
        })
    }

    fn new_world(&self) -> Result<NewWorldSites, Missing> {
        Ok(NewWorldSites {
            last_button_call: self.call_to(
                place::NEW_WORLD_LAST_BUTTON_CALL,
                function::NEW_WORLD_BUTTON,
            )?,
            make_button: self.site(place::NEW_WORLD_BUTTON)?,
            click_call: self.call_to(place::NEW_WORLD_CLICK_CALL, function::NEW_WORLD)?,
            prompt_call: self.call_to(place::NEW_WORLD_PROMPT_CALL, function::NEW_WORLD)?,
            new_world: self.site(place::NEW_WORLD)?,
            reset_world: self.site(place::WORLD_RESET)?,
            window_store: self.site(place::NEW_WORLD_WINDOW_STORE)?,
            row: self.size_row()?,
        })
    }

    // The called functions are reached through the toolbar build and the editor open, each call checked. The save's
    // and the open's bodies pin the offsets into the core, the world and the item; the slot functions' bodies pin the
    // World Builder state's next state.
    pub(super) fn editor_play(&self) -> Result<EditorPlaySites, Missing> {
        let world_builder = self.slot(function::WORLD_BUILDER_NEXT)?;
        let play_state = self.slot(function::PLAY_STATE_NEXT)?;
        // Its body pins where a world's item keeps its file (`build::editor_play::item`).
        self.accepted(function::WORLD_ITEM_DESTROY)?;
        // Its body pins the copy a world keeps of its last save (`build::editor_play::world`).
        self.accepted(function::DOCUMENT_SAVE)?;
        let editor_read = self.site(place::EDITOR_OPEN_EDITOR_READ)?;
        let content_read = self.site(place::EDITOR_OPEN_CONTENT_READ)?;
        Ok(EditorPlaySites {
            redo_add_call: self.call_to(place::EDITOR_REDO_ADD_CALL, function::TOOLBAR_ADD)?,
            toolbar_add: self.site(place::TOOLBAR_ADD)?,
            toolbar_button: self.site(place::TOOLBAR_BUTTON)?,
            string_assign: self.site(place::STRING_ASSIGN)?,
            save: self.site(place::EDITOR_SAVE)?,
            data_free: self.site(place::DATA_FREE)?,
            editor_instance_rva: self.instance(&editor_read, WORLD_EDITOR_NAME)?,
            editor_read,
            last_open_set: self.site(place::LAST_OPEN_SET)?,
            content_manager_rva: self.instance(&content_read, CONTENT_MANAGER_NAME)?,
            content_read,
            content_by_path: self.site(place::CONTENT_BY_PATH)?,
            content_id: self.site(place::CONTENT_ID)?,
            world_builder_slot_rva: world_builder.rva,
            world_builder_next: self.site(place::WORLD_BUILDER_NEXT)?,
            play_state_slot_rva: play_state.rva,
            play_state_next: self.site(place::PLAY_STATE_NEXT)?,
            start_fill: self.site(place::START_FILL)?,
            auto_open_browser_call: self.site(place::AUTO_OPEN_BROWSER_CALL)?,
            browser_show: self.site(place::BROWSER_SHOW)?,
            culling: self.culling()?,
            icon_folder: self.icon_folder(),
            bindings: [
                self.bindings(
                    place::CHARACTER_BINDINGS_TABLE,
                    "sm.character's binding table",
                )?,
                self.bindings(place::WORLD_BINDINGS_TABLE, "the world's binding table")?,
                self.bindings(
                    place::WORLD_METHODS_BINDINGS_TABLE,
                    "the world's method binding table",
                )?,
                self.bindings(place::PHYSICS_BINDINGS_TABLE, "sm.physics's binding table")?,
            ],
        })
    }

    // TileEditorState's slot, its load and TileEditor's constructor: their bodies pin where the state keeps the editor
    // and where the editor keeps its camera (`build::tile_builder`). New Tile and Play are separate results, so either
    // can be missing without the rest.
    pub(super) fn tile_editor(&self) -> Result<TileEditorSites, Missing> {
        let slot = self.slot(function::TILE_EDITOR_NEXT)?;
        Ok(TileEditorSites {
            slot: StateSlot {
                slot_rva: slot.rva,
                next: self.site(place::TILE_EDITOR_NEXT)?,
            },
            state_load: self.site(place::TILE_EDITOR_LOAD)?,
            constructor: self.site(place::TILE_EDITOR_CONSTRUCT)?,
            new_tile: self.new_tile(),
            play: self.tile_play(),
        })
    }

    fn new_tile(&self) -> Result<NewTileSites, Missing> {
        let button = |place| self.call_to(place, function::NEW_TILE_BUTTON);
        Ok(NewTileSites {
            button_calls: [
                button(place::NEW_TILE_FIRST_BUTTON_CALL)?,
                button(place::NEW_TILE_SECOND_BUTTON_CALL)?,
                button(place::NEW_TILE_THIRD_BUTTON_CALL)?,
                button(place::NEW_TILE_FOURTH_BUTTON_CALL)?,
            ],
            last_button_call: button(place::NEW_TILE_LAST_BUTTON_CALL)?,
            make_button: self.site(place::NEW_TILE_BUTTON)?,
            click_call: self.call_to(place::NEW_TILE_CLICK_CALL, function::NEW_TILE_REQUEST)?,
            request: self.site(place::NEW_TILE_REQUEST)?,
            shown_with: self.site(place::NEW_TILE_SHOWN_WITH)?,
            window_store: self.site(place::NEW_TILE_WINDOW_STORE)?,
            row: self.size_row()?,
        })
    }

    // The tile toolbar's last add, checked to call the World Builder's toolbar add, and the File menu's save chain.
    // The calls along the chain are kept as sites because their bodies pin the layouts Play reads.
    fn tile_play(&self) -> Result<TilePlaySites, Missing> {
        Ok(TilePlaySites {
            toolbar_last_add_call: self
                .call_to(place::TILE_TOOLBAR_LAST_ADD_CALL, function::TOOLBAR_ADD)?,
            save_menu_check_call: self
                .call_to(place::TILE_SAVE_MENU_CHECK_CALL, function::TILE_SAVE_CHECK)?,
            save_check: self.site(place::TILE_SAVE_CHECK)?,
            save_then_call: self.call_to(place::TILE_SAVE_THEN_CALL, function::TILE_SAVE)?,
            save: self.site(place::TILE_SAVE)?,
            save_as: self.site(place::TILE_SAVE_AS)?,
            path: self.site(place::TILE_PATH)?,
            save_kept: self.site(place::TILE_SAVE_KEPT).ok(),
        })
    }

    // NodeEntityType's destructor's two reads, of the culling entity's id (a dword) and the registry (a pointer), each
    // in .data, and the lookup it calls. Its body pins the job's and the node list's offsets (`build::editor_play`).
    fn culling(&self) -> Result<CullingSites, Missing> {
        let id_read = self.site(place::NODE_CULLING_ID_READ)?;
        let registry_read = self.site(place::NODE_CULLING_REGISTRY_READ)?;
        let id_rva = id_read.dword_read_target().ok_or(Missing {
            what: CULLING_ID_NAME,
            why: Why::Changed(id_read.rva),
        })?;
        self.inside(".data", id_rva, DWORD_LEN, DWORD_LEN, CULLING_ID_NAME)?;
        Ok(CullingSites {
            id_read,
            id_rva,
            registry_rva: self.instance(&registry_read, ENTITY_REGISTRY_NAME)?,
            registry_read,
            lookup: self.site(place::ENTITY_COMPONENT)?,
        })
    }

    // The DirectoryManager's instance, taken from the read in a mod's folder registration (whose body pins it), and
    // the register function the outfit pieces' folder setup calls.
    fn icon_folder(&self) -> Result<IconFolderSites, Missing> {
        let directories_read = self.site(place::MOD_FOLDER_DIRECTORIES_READ)?;
        Ok(IconFolderSites {
            directories_rva: self.instance(&directories_read, DIRECTORY_MANAGER_NAME)?,
            directories_read,
            register: self.site(place::CONTENT_REGISTER)?,
        })
    }

    // A registrar's `lea` of its binding table, which must lie pointer-aligned in .rdata.
    fn bindings(&self, place: Place, what: &'static str) -> Result<Bindings, Missing> {
        let lea = self.site(place)?;
        let table_rva = lea.lea_target().ok_or(Missing {
            what,
            why: Why::Changed(lea.rva),
        })?;
        self.inside(".rdata", table_rva, 2 * POINTER_LEN, POINTER_LEN, what)?;
        Ok(Bindings { lea, table_rva })
    }
}
