//! Play from the world editor: the toolbar the button joins, the editor's save, the start of a Creative game as the
//! menu's Create makes it, the two states' next-state slots, and the Lua binding tables the spawn goes through.
//!
//! The editor's second toolbar (undo, redo, share, exit) is built item by item. Share World is added through a helper
//! that takes its name, icon and click handler, and Play is added the same way right after Redo. A click saves the
//! world as the File menu's Save does, then turns it into a game the way the Creative menu's Create does (the world's
//! content id and file, no save file), and the World Builder state asks for the game state next. When the game's Exit
//! asks PlayState for the menu, the answer is the world editor. The game script spawns a new player at (16, 16) after
//! loading cell (0, 0) and casting down there; those three calls are where the editor camera's position goes in.

use crate::game::build::Site;
use crate::game::discover::Missing;

/// The vtable slot of a game state that returns the state the loop runs next: 0 to stay, otherwise a `state` number.
#[cfg(test)]
pub const NEXT_STATE_SLOT: u32 = 27;

#[derive(Debug, PartialEq, Eq)]
pub struct EditorPlaySites {
    /// `call AddItem` for Redo in the editor's GUI build. Retargeted so Play is added right after it.
    pub redo_add_call: Site,
    /// `Item* AddItem(Toolbar*, Item*)`, which the retargeted call still makes first.
    pub toolbar_add: Site,
    /// `Item* AddButton(Toolbar*, std::string* name, std::string* icon, std::function<void()>* on_click, bool)`, as
    /// the build adds Share World with it.
    pub toolbar_button: Site,
    /// `std::string& std::string::assign(std::string*, const char*)`, which sets Share World's tooltip.
    pub string_assign: Site,
    /// `void Save(Core*)`, the File menu's Save. Writes the world into its content item, or opens the game's Save As
    /// for a world never saved.
    pub save: Site,
    /// `void Free(Value*)`: frees what one of the game's data values holds (see `data`).
    pub data_free: Site,
    /// `mov rcx, [rip + disp32]` in the editor's open-with-checks, which loads the editor instance.
    pub editor_read: Site,
    pub editor_instance_rva: u32,
    /// `void SetLastOpenFile(Editor*, std::string*)`: the world the editor opens when it starts.
    pub last_open_set: Site,
    /// `mov rcx, [rip + disp32]` in the same function, which loads the content manager.
    pub content_read: Site,
    pub content_manager_rva: u32,
    /// `shared_ptr<Item>* ByPath(Manager*, shared_ptr<Item>* out, std::string* path)`.
    pub content_by_path: Site,
    /// `UgcIdPair* IdOf(Item*, UgcIdPair* out)`.
    pub content_id: Site,
    /// The World Builder state's next-state slot and the function in it (`mov eax, [rcx + state::NEXT]`).
    pub world_builder_slot_rva: u32,
    pub world_builder_next: Site,
    /// The same for PlayState.
    pub play_state_slot_rva: u32,
    pub play_state_next: Site,
    /// `bool Fill(std::string* name, u32 mode, std::string* data, UgcIdPair* custom_game, UgcIdPair* world,
    /// std::vector<UgcIdPair>* mods, StartInfo*)`, as the Creative menu's Create calls it.
    pub start_fill: Site,
    /// The `lea` of each binding table a registrar hands to the game's Lua, and the table itself: `sm.character`, the
    /// world's two tables and `sm.physics`.
    pub bindings: [Bindings; 4],
    /// AutoOpen's call of `void ShowBrowser(Browser*, bool)` as the editor starts; the browser is shown when the
    /// world it opened is not the last file. Never patched, only followed to the function.
    pub auto_open_browser_call: Site,
    pub browser_show: Site,
    pub culling: CullingSites,
    /// Where the button's icon is read from. MyGUI finds a texture only through the game's folder variables, so
    /// Retrofit's folder is registered as one, the way a mod's is (`hooks::maps::editor_play::icon`). Without these
    /// sites the button falls back to the game's own play icon.
    pub icon_folder: Result<IconFolderSites, Missing>,
}

/// What the return to the editor borrows from the Tile Builder's NodeEntityType destructor, which reads the culling
/// entity's id and the entity registry, looks up the render culling and clears its job's node list (the `culling`
/// offsets, pinned by its body). A NodeEntityType created in a world points that list at its own nodes.
#[derive(Debug, PartialEq, Eq)]
pub struct CullingSites {
    /// `mov edx, [rip + disp32]`: the culling entity's id, a dword in .data.
    pub id_read: Site,
    pub id_rva: u32,
    /// `mov rcx, [rip + disp32]`: where the entity registry is kept.
    pub registry_read: Site,
    pub registry_rva: u32,
    /// `Component* Component(Registry*, u32 id)`.
    pub lookup: Site,
}

/// The render culling a NodeEntityType sets: a pointer to its job at `JOB`, and in the job a pointer to the node
/// list at `NODES` (a std::vector of 0x30-byte nodes walked every frame), null for none.
pub mod culling {
    pub const JOB: usize = 0x68;
    pub const NODES: usize = 0x10;
}

/// A game state's next-state slot in its vtable, and the function the slot holds.
#[derive(Debug, PartialEq, Eq)]
pub struct StateSlot {
    pub slot_rva: u32,
    pub next: Site,
}

#[derive(Debug, PartialEq, Eq)]
pub struct IconFolderSites {
    /// `mov rcx, [rip + disp32]` in a mod's folder registration: where the DirectoryManager is kept.
    pub directories_read: Site,
    pub directories_rva: u32,
    /// `bool DirectoryManager::register(manager, const std::string* name, const std::string* folder)`.
    pub register: Site,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Bindings {
    pub lea: Site,
    /// An array of `{const char* name, lua_CFunction}` in .rdata, ending in two nulls.
    pub table_rva: u32,
}

impl EditorPlaySites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> Vec<(&'static str, &Site)> {
        let [character, world, world_methods, physics] = &self.bindings;
        let icon_folder = self.icon_folder.iter().flat_map(|folder| {
            [
                ("mod folder directories read", &folder.directories_read),
                ("content register", &folder.register),
            ]
        });
        let mut sites = vec![
            ("editor redo add call", &self.redo_add_call),
            ("editor toolbar add", &self.toolbar_add),
            ("editor toolbar button", &self.toolbar_button),
            ("string assign", &self.string_assign),
            ("editor save", &self.save),
            ("data free", &self.data_free),
            ("editor open editor read", &self.editor_read),
            ("editor last open set", &self.last_open_set),
            ("editor open content read", &self.content_read),
            ("content by path", &self.content_by_path),
            ("content id", &self.content_id),
            ("world builder next state", &self.world_builder_next),
            ("play state next state", &self.play_state_next),
            ("start fill", &self.start_fill),
            ("character bindings table", &character.lea),
            ("world bindings table", &world.lea),
            ("world methods bindings table", &world_methods.lea),
            ("physics bindings table", &physics.lea),
            (
                "editor auto open browser call",
                &self.auto_open_browser_call,
            ),
            ("editor browser show", &self.browser_show),
            ("node culling id read", &self.culling.id_read),
            ("node culling registry read", &self.culling.registry_read),
            ("entity component lookup", &self.culling.lookup),
        ];
        sites.extend(icon_folder);
        sites
    }
}

/// The bindings the spawn goes through, each found in one of the tables above.
pub const CREATE_CHARACTER: &str = "createCharacter";
pub const LOAD_CELL: &str = "loadCell";
pub const SPHERECAST: &str = "spherecast";

/// The loop's state numbers.
pub mod state {
    pub const GAME: u32 = 2;
    pub const MENU: u32 = 3;
    pub const TILE_EDITOR: u32 = 4;
    pub const WORLD_EDITOR: u32 = 5;
    /// Pointer to the start info all states share and the fill writes. Confirmed on a live GameState.
    pub const START_INFO: usize = 0x8;
    /// In the start info, the std::string path of the game's save file, or ":memory:" for a game without one. The
    /// fill builds its parameters on the stack with the path at +0x80 and copies them to start info +0x38 (1.1.0.915:
    /// fill 0x25fc00, copy 0x260fb0); the fill's digest pins both offsets. No digest pins `START_INFO` itself
    /// (PlayState's start leaves it to a function it jumps to), so the editors' Play and this read rely on the value
    /// read in 1.1.0.915. A build whose fill differs turns this read off (`AlertSites::save_path_pinned`).
    pub const SAVE_PATH: usize = 0xb8;
    /// The World Builder state's next state, read by its slot (whose digest pins it).
    pub const NEXT: usize = 0x278;
}

/// The editor instance. The camera's position and far plane and the world's bounds are in `build::big_maps::editor`.
pub mod editor {
    /// Pointer to the editor's core, which the File menu saves and NewWorld resets.
    pub const CORE: usize = 0x18;
    /// Ten f32 starting with yaw at 0x74: pitch at 0x78, the orbit distance at 0x80 and the two targets at 0x84 and
    /// 0x90. The camera is rebuilt from them every frame, and the editor resets them when it opens a world.
    pub const CAMERA: usize = 0x74;
    pub const CAMERA_FLOATS: usize = 10;
    /// `*mut` the World Browser, which AutoOpen shows or hides (its digest pins it).
    pub const BROWSER: usize = 0x130;
}

/// The editor's core. At `WORLD`, a pointer to a pointer to the world, whose file path is the std::string at
/// `world::PATH` and is empty for a world never saved (AutoOpen reads it that way; the save's digest pins both).
pub mod editor_core {
    pub const WORLD: usize = 0x4d8;
}

/// A world, as the game keeps one of its documents. At `SAVED`, a pointer to a copy of its data as last saved (see
/// `data`), or null. The document save writes only when the data's hash differs from the copy's; it then swaps a new
/// copy in and frees the old one, whether or not the write succeeded (its digest pins all of this).
pub mod world {
    pub const SAVED: usize = 0x18;
    pub const PATH: usize = 0x20;
}

/// A value of the game's data: a kind byte, 16 bytes of payload (a pointer for a table, list or text) and the names a
/// table's keys are hashed with. An empty value hashes unlike any table and its free frees nothing; swapping in a new
/// copy leaves the names alone (read in the document save and the value's swap, copy, hash and free).
pub mod data {
    pub const EMPTY: u8 = 0;
    pub const HELD: usize = 0x8;
    pub const NAMES: usize = 0x18;
    pub const SIZE: usize = 0x20;
}

/// A content item.
pub mod item {
    /// The item's kind, a u32: `WORLD` for a world (the open-with-checks refuses any other; its digest pins it).
    pub const KIND: usize = 0x8;
    pub const WORLD: u32 = 4;
    /// The std::string the Creative menu passes as the world's file, `$CONTENT_<local id>/<name>.world` (checked at
    /// run time). It is the first of the two strings a world item adds to the base, pinned by its destructor's
    /// digest.
    pub const WORLD_FILE: usize = 0x310;
}

/// A toolbar item's tooltip (a std::string) and icon tint (a MyGUI Colour, four floats), where the build writes Share
/// World's lilac (0.81, 0.82, 0.99). The build's digest pins both.
pub const ITEM_TOOLTIP: usize = 0x60;
pub const ITEM_TINT: usize = 0x80;

/// The start mode for a Creative game on a custom world (CreativeCustomGame), and the save name the game uses when it
/// keeps no save file.
pub const CUSTOM_GAME_MODE: u32 = 4;
pub const NO_SAVE_FILE: &std::ffi::CStr = c":memory:";
