//! Big maps in the game's own world editor.
//!
//! The editor draws a whole map at once: the ground in a fixed square around the origin, and every cell's objects,
//! which the engine's render scene can hold for at most 64 x 64 cells. In a game the same terrain surface draws only
//! a window around the player: SetCentre gets the player's position, and the ground and objects are in window mode.
//! The editor's update passes 0, 0 to SetCentre every frame and leaves both modes on the whole map. WorldData's load
//! refuses any file that reaches past -32..32 cells.

mod new_world;
mod reach;
mod streamed;

pub use new_world::{EDITOR_WINDOW, NewWorldSites, window as new_world_window};
pub use reach::{
    GAME_LIST_SLOTS, GAME_STORE_FIRST, GAME_STORE_LAST, GAME_STORE_LEN, LEVELS, REGION_METRES,
    ReachSites, ReachTables, SIZES, STORE_BRANCH,
};
#[cfg(test)]
pub use streamed::SETTINGS_DONE_LEN;
pub use streamed::{
    SCRIPT_GAVE_STATIC, STATIC_MOST_CELLS, StreamedTerrainSites, WORLD_BUILDER_MODES, settings,
};

use super::Site;
use crate::game::discover::Missing;

#[derive(Debug, PartialEq, Eq)]
pub struct BigMapsSites {
    /// `call SetCentre` in the editor's update, after `xor r8d,r8d; xor edx,edx`. Retargeted so the centre follows
    /// the camera's target.
    pub centre_call: Site,
    /// `void SetCentre(surface, int x, int y)`, in metres. Moves the centre only when it changes by more than 3 m.
    pub set_centre: Site,
    /// `mov r15, [rip + disp32]` at the update's start, which loads the editor instance.
    pub editor_read: Site,
    pub editor_instance_rva: u32,
    /// The surface's finish. Never called; its body pins the `surface` offsets.
    pub surface_finish: Site,
    /// The editor's world open. Never called; its body pins the bounds in `editor`.
    pub world_open: Site,
    /// The ground's window. Never called; its body pins `ground::MODE`.
    pub ground_window: Site,
    /// The objects' window. Never called; its body pins `assets::MODE`.
    pub assets_window: Site,
    /// WorldData's load, from the read of the world's least x through the last of its four bound checks
    /// (`SizeChecks`).
    pub size_checks: Site,
    /// The places the editor's own draw distance hooks. Optional: without them the window reaches as far as the
    /// player's graphics level allows.
    pub reach: Result<ReachSites, Missing>,
    /// The New World window's sizes. Optional; the window around the camera works without them.
    pub new_world: Result<NewWorldSites, Missing>,
}

impl BigMapsSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> Vec<(&'static str, &Site)> {
        let own = [
            ("world editor centre call", &self.centre_call),
            ("surface set centre", &self.set_centre),
            ("world editor instance read", &self.editor_read),
            ("surface finish", &self.surface_finish),
            ("world editor open", &self.world_open),
            ("ground window", &self.ground_window),
            ("assets window", &self.assets_window),
            ("world size checks", &self.size_checks),
        ];
        own.into_iter()
            .chain(self.reach.iter().flat_map(ReachSites::sites))
            .chain(self.new_world.iter().flat_map(NewWorldSites::sites))
            .collect()
    }
}

/// A cell's side in metres, converting the bounds' unit (cells) to SetCentre's (metres).
pub const CELL_METRES: i32 = 64;
/// The engine's cell range per side, least and one past the last. The world settings builder (`streamed`) clamps
/// every world's bounds to it, -136 and 135, right before `StreamedTerrainSites::settings_done`.
pub const ENGINE_CELLS: [i32; 2] = [-136, 136];
/// The most cells per side Retrofit opens in the editor: the largest map that still fits the engine's range with the
/// six cells of padding `terrain_custom.lua` adds on each side.
pub const MOST_CELLS: i32 = 256;
/// The most cells per side the editor's whole-map drawing can hold: 64 x 64 cells of four culling groups each fill
/// the render scene's 16384, and the ground's fixed square spans 69 cells around the origin.
pub const WHOLE_MOST_CELLS: i32 = 64;

/// The editor instance.
pub mod editor {
    /// Four i32 in cells: the open world's least x, one past its last x, its least y and one past its last y. The
    /// world open copies WorldData's bounds here in that order.
    pub const BOUNDS: usize = 0x64;
    /// Two f32, x and y in metres: the point the camera looks at and orbits (found at run time; no digest pins it).
    pub const TARGET: usize = 0x84;
    /// Three f32, x, y and z in metres: the camera's position (checked at run time).
    pub const EYE: usize = 0x54;
    /// f32 in metres: the camera's far plane, past which nothing is drawn. The editor's constructor writes
    /// `GAME_FAR_METRES` here once, after fov 60, 1920 x 1080 and the 1 m near plane at 0x30..0x40.
    pub const FAR: usize = 0x40;
    pub const GAME_FAR_METRES: f32 = 4500.0;
}

/// The terrain surface SetCentre takes.
pub mod surface {
    /// The ground's part (Terrain3Surface), null when the surface has none.
    pub const GROUND: usize = 0x28;
    /// The objects' part (Terrain3Assets), null when the surface has none.
    pub const ASSETS: usize = 0x38;
}

/// The ground's part. The i32 at `MODE` is `WHOLE` for the fixed square around the origin, `WINDOW` for the regions
/// around the centre.
pub mod ground {
    pub const MODE: usize = 0xc_4180;
}

/// The objects' part. The i32 at `MODE` is `WHOLE` for every cell, `WINDOW` for cells by distance from the centre.
/// Mode 2 also loads every cell; the editor never uses it and Retrofit does not set it.
pub mod assets {
    pub const MODE: usize = 0xf8;
}

pub const WHOLE: i32 = 1;
pub const WINDOW: i32 = 0;

/// The four checks of a world's bounds in WorldData's load, as the game compiles them:
///
/// ```text
/// mov eax, [rbp - 0x45]    ; least x
/// cmp eax, -32
/// jl refuse
/// cmp r13d, -32            ; least y
/// jl refuse
/// cmp r12d, 32             ; x past the last cell
/// jg refuse
/// cmp r15d, 32             ; y past the last cell
/// jg refuse
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SizeChecks<'a> {
    /// `mov eax, [rbp + disp8]`, which the hook's replacement code runs again.
    pub load: &'a [u8],
    /// Each check's compare, without its branch.
    pub compares: [&'a [u8]; 4],
    /// Where every branch refuses the file.
    pub refuse_rva: u32,
}

/// The game's cell limit per side: it opens nothing below `-GAME_HALF_CELLS` or past `GAME_HALF_CELLS`.
pub const GAME_HALF_CELLS: i8 = 32;
const LOAD: [u8; 2] = [0x8b, 0x45];
const COMPARES: [[u8; 3]; 4] = [
    [0x83, 0xf8, GAME_HALF_CELLS.wrapping_neg() as u8],
    [0x41, 0x83, 0xfd],
    [0x41, 0x83, 0xfc],
    [0x41, 0x83, 0xff],
];
/// Each compare's immediate after its `COMPARES` bytes; none for the first, whose bytes already end with it.
const IMMEDIATES: [Option<i8>; 4] = [
    None,
    Some(-GAME_HALF_CELLS),
    Some(GAME_HALF_CELLS),
    Some(GAME_HALF_CELLS),
];
pub const JL_REL32: [u8; 2] = [0x0f, 0x8c];
pub const JG_REL32: [u8; 2] = [0x0f, 0x8f];
const BRANCHES: [[u8; 2]; 4] = [JL_REL32, JL_REL32, JG_REL32, JG_REL32];
pub const SIZE_CHECKS_LEN: usize = 42;

impl BigMapsSites {
    /// The checks, if the site still has their shape and all four branch to the same refusal.
    pub fn size_checks(&self) -> Option<SizeChecks<'_>> {
        let bytes = &self.size_checks.bytes[..];
        if bytes.len() != SIZE_CHECKS_LEN || bytes[..LOAD.len()] != LOAD {
            return None;
        }
        let load = &bytes[..LOAD.len() + 1];
        let mut at = load.len();
        let mut compares = [&bytes[..0]; 4];
        let mut refuse = None;
        for (index, ((prefix, immediate), branch)) in
            COMPARES.iter().zip(IMMEDIATES).zip(BRANCHES).enumerate()
        {
            let length = prefix.len() + usize::from(immediate.is_some());
            let compare = &bytes[at..at + length];
            let shaped = compare[..prefix.len()] == *prefix
                && immediate.is_none_or(|value| compare[prefix.len()] == value as u8);
            at += length;
            let displacement = bytes[at..at + 6]
                .strip_prefix(&branch)
                .and_then(|rest| rest.first_chunk::<4>())
                .map(|rel| i32::from_le_bytes(*rel))?;
            at += 6;
            let target = self
                .size_checks
                .rva
                .checked_add(at as u32)?
                .checked_add_signed(displacement)?;
            if !shaped || refuse.is_some_and(|first| first != target) {
                return None;
            }
            refuse = Some(target);
            compares[index] = compare;
        }
        Some(SizeChecks {
            load,
            compares,
            refuse_rva: refuse?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::stored_exe::stored;

    const RVA: u32 = 0x1000;
    // The refusal lies this far past the site's end, as in the game's builds.
    const PAST_END: i32 = 0xe0;

    // Assembled from the pieces rather than written out; the branch distances follow from the layout.
    fn check_bytes() -> Vec<u8> {
        let mut bytes = vec![LOAD[0], LOAD[1], 0xbb];
        for ((prefix, immediate), branch) in COMPARES.iter().zip(IMMEDIATES).zip(BRANCHES) {
            bytes.extend_from_slice(prefix);
            bytes.extend(immediate.map(|value| value as u8));
            bytes.extend_from_slice(&branch);
            let end = bytes.len() as i32 + 4;
            bytes.extend_from_slice(&(SIZE_CHECKS_LEN as i32 - end + PAST_END).to_le_bytes());
        }
        bytes
    }

    fn sites(bytes: Vec<u8>) -> BigMapsSites {
        let site = |bytes: Vec<u8>| Site { rva: RVA, bytes };
        BigMapsSites {
            centre_call: site(Vec::new()),
            set_centre: site(Vec::new()),
            editor_read: site(Vec::new()),
            editor_instance_rva: 0,
            surface_finish: site(Vec::new()),
            world_open: site(Vec::new()),
            ground_window: site(Vec::new()),
            assets_window: site(Vec::new()),
            size_checks: site(bytes),
            reach: Ok(ReachSites::none()),
            new_world: Ok(NewWorldSites::none()),
        }
    }

    #[test]
    fn the_four_checks_give_their_compares_and_one_refusal() {
        let sites = sites(check_bytes());
        let checks = sites.size_checks().expect("the game's shape");
        assert_eq!(checks.load, [0x8b, 0x45, 0xbb]);
        assert_eq!(checks.compares[0], [0x83, 0xf8, 0xe0]);
        assert_eq!(checks.compares[1], [0x41, 0x83, 0xfd, 0xe0]);
        assert_eq!(checks.compares[2], [0x41, 0x83, 0xfc, 0x20]);
        assert_eq!(checks.compares[3], [0x41, 0x83, 0xff, 0x20]);
        assert_eq!(
            checks.refuse_rva,
            RVA + SIZE_CHECKS_LEN as u32 + PAST_END as u32
        );
    }

    #[test]
    fn any_other_shape_has_no_checks() {
        let good = check_bytes();
        // Every byte except the load's displacement and the branch distances, which only move the refusal.
        let distances: Vec<usize> = [12, 22, 32, 42]
            .iter()
            .flat_map(|end| end - 4..*end)
            .collect();
        for at in (0..SIZE_CHECKS_LEN).filter(|at| !distances.contains(at) && *at != 2) {
            let mut bytes = good.clone();
            bytes[at] ^= 0x01;
            assert_eq!(sites(bytes).size_checks(), None, "byte {at} changed");
        }
        assert_eq!(
            sites(good[..SIZE_CHECKS_LEN - 1].to_vec()).size_checks(),
            None
        );
        let mut longer = good.clone();
        longer.push(0x90);
        assert_eq!(sites(longer).size_checks(), None);
    }

    #[test]
    fn a_branch_that_refuses_elsewhere_has_no_checks() {
        for end in [12, 22, 32, 42] {
            let mut bytes = check_bytes();
            bytes[end - 4] = bytes[end - 4].wrapping_add(1);
            assert_eq!(
                sites(bytes).size_checks(),
                None,
                "the branch ending at {end}"
            );
        }
    }

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn each_build_has_the_checks() {
        for exe in stored() {
            let sites = exe.big_maps();
            let checks = sites.size_checks().expect("the game's shape");
            assert_eq!(checks.load, [0x8b, 0x45, 0xbb], "{}", exe.version);
            assert_eq!(
                checks.refuse_rva,
                sites.size_checks.rva + 0x10a,
                "{}",
                exe.version
            );
        }
    }
}
