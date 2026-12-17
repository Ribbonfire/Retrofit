//! Streams a big World Builder world's ground around the player, the way Survival's is.
//!
//! The builder fills a world's settings from its game mode's defaults, then from the world class's script, then, for
//! a World Builder world (game modes 4 and 0x11), from the file's bounds, and clamps the bounds to the engine's range.
//! The defaults of all but two game modes set the "static terrain" byte, which makes World::create build every cell
//! up front and keep it: an empty 256 x 256 world costs 15 GB and 152 s that way. With the byte cleared the cells
//! load around the players as in Survival (measured: 1.9 GB, 7.3 s).

use crate::game::build::Site;

#[derive(Debug, PartialEq, Eq)]
pub struct StreamedTerrainSites {
    /// `mov eax, [rip + disp32]`: the builder's read of the game mode, which decides whether the file's bounds count.
    pub mode_read: Site,
    /// `cmp qword [rip + disp32], 0` right after the four bound clamps, where the settings are final. Replaced by a
    /// jump; the stub runs the compare again for the `jne` that follows.
    pub settings_done: Site,
}

/// The settings the builder fills, in rdi throughout.
pub mod settings {
    /// Four i32 in cells: least x, most x, least y, most y, all inside the world.
    pub const BOUNDS: usize = 0x14;
    /// A byte; nonzero builds every cell up front and keeps it.
    pub const STATIC: usize = 0x25;
}

/// Offset from rbp in the builder's frame of a flag that is nonzero when the world class's script set `isStatic`;
/// the builder has by then copied that into `settings::STATIC` (0x8ce550 in 1.1.0.915).
pub const SCRIPT_GAVE_STATIC: i32 = 0x11c;
/// The game modes of a World Builder world, CreativeCustom and its multiplayer twin, for which the builder takes the
/// file's bounds (the compares right after `StreamedTerrainSites::mode_read`).
pub const WORLD_BUILDER_MODES: [u32; 2] = [4, 0x11];
/// The most cells a World Builder world keeps as static terrain: 32 x 32, the largest size the game's New World
/// window offers. A bigger one streams unless its world script asks for static terrain.
pub const STATIC_MOST_CELLS: i32 = 1024;

const CMP_QWORD_RIP: [u8; 3] = [0x48, 0x83, 0x3d];
pub const SETTINGS_DONE_LEN: usize = 8;

impl StreamedTerrainSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> Vec<(&'static str, &Site)> {
        vec![
            ("world settings mode read", &self.mode_read),
            ("world settings done", &self.settings_done),
        ]
    }

    /// The game mode's dword, if the read still has its shape.
    pub fn mode_rva(&self) -> Option<u32> {
        self.mode_read.dword_read_target()
    }

    /// The qword the compare tests against zero, if the compare still has its shape.
    pub fn settings_done_rva(&self) -> Option<u32> {
        let Ok::<[u8; SETTINGS_DONE_LEN], _>([c0, c1, c2, d0, d1, d2, d3, zero]) =
            self.settings_done.bytes[..].try_into()
        else {
            return None;
        };
        if [c0, c1, c2] != CMP_QWORD_RIP || zero != 0 {
            return None;
        }
        self.settings_done.past_end([d0, d1, d2, d3])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::stored_exe::stored;

    fn sites(mode_read: &[u8], settings_done: &[u8]) -> StreamedTerrainSites {
        StreamedTerrainSites {
            mode_read: Site {
                rva: 0x1000,
                bytes: mode_read.to_vec(),
            },
            settings_done: Site {
                rva: 0x2000,
                bytes: settings_done.to_vec(),
            },
        }
    }

    #[test]
    fn the_reads_give_their_globals() {
        let sites = sites(
            &[0x8b, 0x05, 0x10, 0x00, 0x00, 0x00],
            &[0x48, 0x83, 0x3d, 0xf8, 0xff, 0xff, 0xff, 0x00],
        );
        assert_eq!(sites.mode_rva(), Some(0x1016));
        assert_eq!(sites.settings_done_rva(), Some(0x2000));
    }

    #[test]
    fn any_other_shape_gives_none() {
        let mode = [0x8b, 0x05, 0x10, 0, 0, 0];
        let done = [0x48, 0x83, 0x3d, 0x10, 0, 0, 0, 0];
        for at in [0, 1] {
            let mut bytes = mode;
            bytes[at] ^= 1;
            assert_eq!(sites(&bytes, &done).mode_rva(), None, "mode byte {at}");
        }
        for at in [0, 1, 2, 7] {
            let mut bytes = done;
            bytes[at] ^= 1;
            assert_eq!(
                sites(&mode, &bytes).settings_done_rva(),
                None,
                "compare byte {at}"
            );
        }
        assert_eq!(sites(&mode[..5], &done).mode_rva(), None);
        assert_eq!(sites(&mode, &done[..7]).settings_done_rva(), None);
    }

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn each_build_reads_the_mode_and_tests_one_global() {
        for exe in stored() {
            let sites = exe.streamed_terrain();
            assert!(sites.mode_rva().is_some(), "{}", exe.version);
            assert!(sites.settings_done_rva().is_some(), "{}", exe.version);
        }
    }
}
