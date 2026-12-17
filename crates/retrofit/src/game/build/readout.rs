//! Where the performance readout lives: a TextBox added under the HUD's root, made and written through the exe's
//! own MyGUI (3.4.2, statically linked) from PlayState's GUI step, and shown only while the game shows its HUD.
//!
//! The hook reaches the HUD along the pointers the game itself follows in that step: PlayState's GUI at
//! `PLAY_STATE_GUI_OFFSET` (the step hands it to the GUI's frame), the frame's InGameGuiManager at
//! `GUI_MANAGER_OFFSET` (the frame runs its update), and the manager's HudGui2 at `MANAGER_HUD_OFFSET`, the alert's
//! too (the update writes the HUD's hidden flag through it). Each offset is a displacement in an instruction of a
//! function discovery accepts by its digest, which pins it.

use super::Site;
use super::mygui::MyGuiSites;

/// PlayState's GUI step `(this, dt)`: the main loop calls it every frame of a world, and it runs the GUI's frame, whose
/// InGameGuiManager update sets this frame's HUD flags. The hook takes the slot discovery found.
#[cfg(test)]
pub const PLAY_STATE_GUI_SLOT: u32 = 8;
/// HudGui2's build `(this)`, which makes the HUD's root as a world loads.
#[cfg(test)]
pub const HUD_BUILD_SLOT: u32 = 1;
/// `TextBox::getTextSize`, the first slot after `getTextRegion`, the TextBox's own two after Widget's 15.
#[cfg(test)]
pub const TEXTBOX_TEXT_SIZE_SLOT: u32 = 16;
/// `Widget::setPropertyOverride(key, value)`, Widget's last slot: its "Colour" and "Alpha" keys call the setters
/// Detailed's strips take.
#[cfg(test)]
pub const WIDGET_PROPERTY_SLOT: u32 = 14;

/// In PlayState, its GUI: the step's `mov rcx, [rcx + 0x2e0]` before it calls the GUI's frame.
pub const PLAY_STATE_GUI_OFFSET: usize = 0x2e0;
/// In the GUI, its InGameGuiManager: the frame's `mov rcx, [r13 + 0x1f0]` before it calls the manager's update.
pub const GUI_MANAGER_OFFSET: usize = 0x1f0;
/// In the HudGui2, the root widget it made ("HUD", on layer Back, the whole view once built): its build's
/// `mov [rsi + 8], rax` right after the root's creation.
pub const HUD_ROOT_OFFSET: usize = 0x8;
/// In the HudGui2, a byte the manager's update sets every frame from the HideGui key, `sm.gui.hideGui` and an open
/// modal GUI: `mov [rsi + 0x70], al`.
pub const HUD_HIDDEN_OFFSET: usize = 0x70;

// Detailed's physics level, reached along the pointers the game tick's hang check follows (HANG_CHECK, whose `this`
// is the GUI at `PLAY_STATE_GUI_OFFSET`, then WORLD_TICK, which it calls for each world) and the field the physics
// step tests for Advanced (PHYSICS_STEP). The world's part of the walk is in WORLD_TICK.
/// In the GUI, what owns the worlds: `mov rdi, [r12 + 0x1a8]`.
pub const GUI_WORLDS_OFFSET: usize = 0x1a8;
/// In that, the worlds' `std::list`, its sentinel node: `mov rdi, [rdi + 0xd0]`. A node's next is its first qword.
pub const WORLD_LIST_OFFSET: usize = 0xd0;
/// In a node of the list, its world: `mov rcx, [rbx + 0x18]`, WORLD_TICK's `this`.
pub const WORLD_NODE_WORLD_OFFSET: usize = 0x18;
/// In a world, its PhysicsBase, which WORLD_TICK hands to the hung flag's test: `mov rcx, [rcx + 0x468]`.
pub const WORLD_PHYSICS_OFFSET: usize = 0x468;
/// In a PhysicsBase, the level it runs at, 8 Advanced, 9 Smart, 10 Smart (Fast), 11 Advanced (Fast), 0..7 Simple 1..8:
/// `mov eax, [rsi + 0x330]` before the step's tests.
pub const PHYSICS_LEVEL_OFFSET: usize = 0x330;

#[derive(Debug, PartialEq, Eq)]
pub struct ReadoutSites {
    /// The GUI step's slot in PlayState's vtable, which the hook takes.
    pub play_gui_slot_rva: u32,
    /// The function the slot holds, which the hook calls first.
    pub play_gui: Site,
    /// HudGui2's vtable, which the manager's HUD must have.
    pub hud_vtable_rva: u32,
    /// What the readout's text box is found, made and written with.
    pub mygui: MyGuiSites,
    /// The game's tick counters (`HoldSites::tick_counters_rva`), for the ticks per second.
    pub tick_counters_rva: u32,
    /// Whether discovery accepted the functions that hold the physics level's offsets: without them Detailed shows no
    /// level and the rest of the readout runs on.
    pub reads_level: bool,
    /// What Detailed's strips are made and drawn with; without it Detailed shows its lines alone.
    pub strips: Option<StripSites>,
}

/// Detailed's strips: a backing widget under the HUD's root holding a plain widget per bar, each given its place,
/// colour and alpha at every reading, under the box's text, whose size places them.
#[derive(Debug, PartialEq, Eq)]
pub struct StripSites {
    /// Widget's vtable, which a widget made as a "Widget" must have.
    pub widget_vtable_rva: u32,
    /// `Widget::setColour(this, const Colour&)`: the colour without its alpha.
    pub set_colour: Site,
    /// `Widget::setAlpha(this, float)`.
    pub set_alpha: Site,
    /// `Widget::setCoord(this, left, top, width, height)`.
    pub set_coord: Site,
    /// `TextBox::getTextSize(this, IntSize* out) -> out`.
    pub text_size: Site,
}

impl StripSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 4] {
        [
            ("widget set colour", &self.set_colour),
            ("widget set alpha", &self.set_alpha),
            ("widget set coord", &self.set_coord),
            ("TextBox text size", &self.text_size),
        ]
    }
}
