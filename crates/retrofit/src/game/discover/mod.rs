//! Finds every place Retrofit works at in the loaded exe, at each start.
//!
//! Each function is reached along the route recorded from the reference build (`reference`, generated from
//! 1.1.0.915) and checked against the reference's body digest. A feature gets its places only when every function
//! holding one was found exactly once with the reference's body; otherwise it gets the first function that failed,
//! and the other features go on without it. No x86 decoder runs here: the routes read .pdata, .rdata, RTTI and rel32
//! fields at offsets the reference gives.

mod body;
mod features;
mod model;
mod pdata;
#[rustfmt::skip]
mod reference;
mod routes;

#[cfg(test)]
mod generate;
#[cfg(test)]
mod spec;
#[cfg(test)]
mod tests;

use std::fmt;

use super::build::{
    AlertSites, BackpackNoneSites, BigMapsSites, BodyIndexSites, BuoyancySites, CellSearchSites,
    ClientPageSites, EditorPlaySites, FittedPageSites, FullModeSites, GenderToggleSites, HoldSites,
    IgnoredTouchSites, ImpulseQueueSites, LevelHoldSites, LiftAimSites, LiftPlaceSites,
    LightPlaceSites, ManifoldSites, MenuLineSites, ModsMenuSites, OnOffRowSites, PageRowSites,
    PartCullSites, PieceIconSites, PieceLayerSites, PieceNameSites, PiecePartSites,
    PieceRedressSites, PieceSites, PieceWireSites, PopupSites, ReadoutRowSites, ReadoutSites,
    RowSolveSites, SenderSites, SensorKeepSites, StreamedTerrainSites, TextureMarkSites,
    ThrusterRaySites, TileEditorSites, TreeInsertSites, TreePairSites, TriggerContactSites,
    TriggerOnceSites, TriggerPairSites, TriggerWalkSites, WeldAimSites,
};
use super::image::Image;
use super::rtti::VtableError;
use reference::FUNCTIONS;

/// What discovery found in the loaded exe, feature by feature.
#[derive(Debug, PartialEq, Eq)]
pub struct Discovery {
    pub solver: Result<SolverPlaces, Missing>,
    pub full_mode: Result<FullModeSites, Missing>,
    pub hold: Result<HoldSites, Missing>,
    pub senders: Result<SenderSites, Missing>,
    pub manifolds: Result<ManifoldSites, Missing>,
    pub tree_pairs: Result<TreePairSites, Missing>,
    pub trigger_contacts: Result<TriggerContactSites, Missing>,
    pub trigger_pairs: Result<TriggerPairSites, Missing>,
    pub body_index: Result<BodyIndexSites, Missing>,
    pub impulse_queue: Result<ImpulseQueueSites, Missing>,
    pub trigger_walk: Result<TriggerWalkSites, Missing>,
    pub trigger_once: Result<TriggerOnceSites, Missing>,
    pub part_cull: Result<PartCullSites, Missing>,
    pub buoyancy: Result<BuoyancySites, Missing>,
    pub tree_insert: Result<TreeInsertSites, Missing>,
    pub sensor_keep: Result<SensorKeepSites, Missing>,
    pub lift_aim: Result<LiftAimSites, Missing>,
    pub lift_place: Result<LiftPlaceSites, Missing>,
    pub ignored_touch: Result<IgnoredTouchSites, Missing>,
    pub cell_search: Result<CellSearchSites, Missing>,
    pub thruster_ray: Result<ThrusterRaySites, Missing>,
    pub texture_mark: Result<TextureMarkSites, Missing>,
    pub light_place: Result<LightPlaceSites, Missing>,
    pub weld_aim: Result<WeldAimSites, Missing>,
    pub row_solve: Result<RowSolveSites, Missing>,
    pub level_hold: Result<LevelHoldSites, Missing>,
    pub page_rows: Result<PageRowSites, Missing>,
    pub display_page: Result<FittedPageSites, Missing>,
    pub client_page: Result<ClientPageSites, Missing>,
    pub on_off_row: Result<OnOffRowSites, Missing>,
    pub popup: Result<PopupSites, Missing>,
    pub alert: Result<AlertSites, Missing>,
    pub readout: Result<ReadoutSites, Missing>,
    pub readout_row: Result<ReadoutRowSites, Missing>,
    pub menu_line: Result<MenuLineSites, Missing>,
    pub mods_menu: Result<ModsMenuSites, Missing>,
    pub backpack_none: Result<BackpackNoneSites, Missing>,
    pub gender_toggle: Result<GenderToggleSites, Missing>,
    pub pieces: Result<PieceSites, Missing>,
    pub piece_icons: Result<PieceIconSites, Missing>,
    pub piece_wire: Result<PieceWireSites, Missing>,
    pub piece_layers: Result<PieceLayerSites, Missing>,
    pub piece_names: Result<PieceNameSites, Missing>,
    pub piece_parts: Result<PiecePartSites, Missing>,
    pub piece_redress: Result<PieceRedressSites, Missing>,
    pub big_maps: Result<BigMapsSites, Missing>,
    pub streamed_terrain: Result<StreamedTerrainSites, Missing>,
    pub editor_play: Result<EditorPlaySites, Missing>,
    pub tile_editor: Result<TileEditorSites, Missing>,
    /// How many of the reference's functions were accepted, of `functions`.
    pub accepted: usize,
    pub functions: usize,
}

/// btDantzigSolver's vtable, its solveMLCP slot and the function the slot holds.
#[derive(Debug, PartialEq, Eq)]
pub struct SolverPlaces {
    pub vtable_rva: u32,
    pub slot_rva: u32,
    pub solve_mlcp_rva: u32,
}

/// The first thing a feature lacks: a function (or a value read from one) and why it was not accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    pub what: &'static str,
    pub why: Why,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The exe's function table (.pdata) is missing or not readable.
    NoFunctionTable,
    /// The class's vtable was not found through RTTI.
    Vtable(VtableError),
    /// A vtable slot holds this address, outside the exe: another module hooked it.
    SlotHolds(u64),
    /// The rel32 call or jump at `site` leads to `target`, outside the exe: another module hooked it.
    BranchOut { site: u32, target: u64 },
    /// No .rdata qword holds the reference function with this index, through which the route finds its vtable.
    Unheld(usize),
    /// The route found this many candidates, not one.
    Candidates(usize),
    /// No rel32 call or jump where the route expects one.
    NoBranch(u32),
    /// The RIP-relative `lea` at `site` loads `target`, outside the exe: another module patched it.
    LeaOut { site: u32, target: u64 },
    /// No RIP-relative `lea` where the route expects one.
    NoLea(u32),
    /// Bytes the route reads are not readable.
    Unreadable(u32),
    /// Found here, but its body is not the reference's: another mod patched it, or a game update changed it.
    Changed(u32),
    /// A value read from an accepted function points somewhere it cannot be.
    Misplaced(u32),
    /// Reached through the reference function with this index, which was not accepted.
    Needs(usize),
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = self.what;
        match self.why {
            Why::NoFunctionTable => write!(f, "the exe has no readable function table (.pdata)"),
            Why::Vtable(error) => write!(f, "{what}: its class's vtable was not found: {error}"),
            Why::SlotHolds(found) => write!(
                f,
                "{what}: its vtable slot holds {found:#x}, outside the exe (another module hooked it)"
            ),
            Why::BranchOut { site, target } => write!(
                f,
                "{what}: the call or jump at RVA {site:#x} leads to {target:#x}, outside the exe (another module \
                 hooked it)"
            ),
            Why::Unheld(function) => write!(
                f,
                "{what}: no vtable slot holds {}, through which its vtable is found (another module hooked that \
                 slot, or a game update changed it)",
                FUNCTIONS[function].name
            ),
            Why::Candidates(0) => write!(
                f,
                "{what} is not in the exe as the reference build has it (another mod patched it, or a game update \
                 changed it)"
            ),
            Why::Candidates(count) => write!(f, "{what}: {count} candidates, not one"),
            Why::NoBranch(site) => write!(f, "{what}: no rel32 call or jump at RVA {site:#x}"),
            Why::LeaOut { site, target } => write!(
                f,
                "{what}: the address loaded at RVA {site:#x} is {target:#x}, outside the exe (another module \
                 patched it)"
            ),
            Why::NoLea(site) => write!(f, "{what}: no RIP-relative address load at RVA {site:#x}"),
            Why::Unreadable(rva) => write!(f, "{what}: RVA {rva:#x} is not readable"),
            Why::Changed(root) => write!(
                f,
                "{what} at RVA {root:#x} is not the reference build's (another mod patched it, or a game update \
                 changed it)"
            ),
            Why::Misplaced(rva) => write!(f, "{what} at RVA {rva:#x} is not where it can be"),
            Why::Needs(function) => write!(f, "{what} needs {}", FUNCTIONS[function].name),
        }
    }
}

impl Missing {
    /// Whether this is `activate` with a body other than the reference's. The standalone hold leaves it so: it patches
    /// the function's entry.
    pub fn activate_changed(&self) -> bool {
        self.what == FUNCTIONS[reference::function::ACTIVATE].name
            && matches!(self.why, Why::Changed(_))
    }
}

/// Every feature's places in `image`.
pub fn discover(image: &Image) -> Discovery {
    features::assemble(image, &routes::find_all(image))
}
