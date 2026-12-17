//! The Tile Builder: its state's next-state slot, the TileEditor the state creates, the New Tile window, and what
//! Play from the Tile Builder needs.
//!
//! TileEditorState's load creates the TileEditor and keeps it in the state. Like the World Builder's, the TileEditor's
//! constructor sets up its camera once, with the far plane at 1500 m, so any part of a tile more than about 1.5 km
//! from the eye is cut off even straight ahead.

mod new_tile;
mod play;

pub use new_tile::{GUI_WINDOW as NEW_TILE_GUI_WINDOW, NewTileSites, window as new_tile_window};
pub use play::TilePlaySites;

use crate::game::build::{Site, StateSlot};
use crate::game::discover::Missing;

#[derive(Debug, PartialEq, Eq)]
pub struct TileEditorSites {
    /// TileEditorState's next-state slot. The loop calls it every frame, so a detour there runs once per Tile Builder
    /// frame.
    pub slot: StateSlot,
    /// TileEditorState's load. Never called; its body pins `tile_editor_state::EDITOR`.
    pub state_load: Site,
    /// The TileEditor's constructor. Never called; its body pins `tile_editor::FAR`.
    pub constructor: Site,
    /// The New Tile window's sizes.
    pub new_tile: Result<NewTileSites, Missing>,
    /// The toolbar's last add, the File menu's save and the tile's path, for Play.
    pub play: Result<TilePlaySites, Missing>,
}

impl TileEditorSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> Vec<(&'static str, &Site)> {
        let own = [
            ("tile editor next state", &self.slot.next),
            ("tile editor state load", &self.state_load),
            ("tile editor constructor", &self.constructor),
        ];
        own.into_iter()
            .chain(self.new_tile.iter().flat_map(NewTileSites::sites))
            .chain(self.play.iter().flat_map(TilePlaySites::sites))
            .collect()
    }
}

/// TileEditorState's vtable slot for its load, which leads discovery to the TileEditor's constructor.
#[cfg(test)]
pub const TILE_EDITOR_LOAD_SLOT: u32 = 17;

/// TileEditorState.
pub mod tile_editor_state {
    /// Pointer to the TileEditor, stored by the state's load, whose digest pins it.
    pub const EDITOR: usize = 0x280;
    /// u32: the state the loop runs next, read by the state's own next-state function, whose digest pins it. The
    /// World Builder's equivalent is `editor_play::state::NEXT`.
    pub const NEXT: usize = 0x288;
}

/// The TileEditor.
pub mod tile_editor {
    /// Pointer to the tile being edited, stored by the editor's set-tile.
    pub const TILE: usize = 0x28;
    /// Pointer to the editor's GUI, on which the save opens the Save As window (the save's digest pins it).
    pub const GUI: usize = 0x90;
    /// Two bytes the save checks first; when both are zero it saves nothing (pinned by the save's digest). A new or
    /// opened tile has both set until it is closed, whether it changed or not, so its save always writes.
    pub const WRITES: usize = 0x100;
    /// A byte, 1 while a named tile's save is waiting for the editor's update (set at 0xf32ff1 in 1.1.0.915). The
    /// update clears it when it picks up the save (0xf2a764), writes, and runs the save's `then` only if the write
    /// succeeded (0xf2a78e). Pinned by the digest of `TilePlaySites::save_kept`.
    pub const SAVE_KEPT: usize = 0x340;
    /// f32 in metres: the camera's far plane. The constructor writes `GAME_FAR_METRES` here once, after fov 45,
    /// 1920 x 1080 and the 0.1 m near plane (the constructor's digest pins it).
    pub const FAR: usize = 0x40;
    pub const GAME_FAR_METRES: f32 = 1500.0;
    /// Three f32, x, y and z in metres: the camera's position. Found at run time rather than in the code: the mouse
    /// wheel moves it, and writing these floats alone is enough to move the view.
    pub const EYE: usize = 0x58;
    /// Fourteen f32 from 0x48 holding the camera's position and rotation: a unit quaternion (x, y, z, w) whose -z is
    /// the view direction, the eye, a second eye the view ignores, and the quaternion again. Opening a tile resets
    /// them to the tile's start, as opening a world does in the World Builder.
    pub const CAMERA: usize = 0x48;
    pub const CAMERA_FLOATS: usize = 14;
    /// Indices of the rotation and the eye within the camera's floats.
    pub const CAMERA_TURN: usize = 0;
    pub const CAMERA_EYE: usize = (EYE - CAMERA) / 4;
}

/// A tile. At `CELLS`, two i32 with its cell counts along x and y, copied from the size New Tile requested. The
/// editor lays the tile out from the origin along +x and +y at height 0, each cell a `CELL_METRES` square (observed
/// at run time).
pub mod tile {
    pub const CELLS: usize = 0x60;
    /// std::string: the folder, `$CONTENT_<local id>` for the player's own tile (the path's digest pins it).
    pub const FOLDER: usize = 0x0;
    /// std::string: the file's name, `<name>.tile`; empty for a tile never saved (the save's digest pins it).
    pub const NAME: usize = 0x20;
}
