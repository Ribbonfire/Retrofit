//! Where the game drops Physics Quality from Advanced to Smart on its own.
//!
//! The rule, as of 1.1.0.915: PhysicsBase's step records each step's time in a ring of four and sets the world's
//! "hung" flag when one sample exceeds 4000 ms or their mean exceeds 1000 ms. While the flag is set, the step drops
//! its world from 8 (Advanced) to 9 (Smart) and from 11 (Advanced Fast) to 10 (Smart Fast). The game tick reads and
//! clears the flag and, with the setting at 8 or 11, stores the lower level, logs "Physics hung!" and shows the red
//! notice. Both drops have to be blocked for the level to stay: otherwise the world falls back, or the setting does
//! and is saved that way.

use super::Site;

/// The game's two Advanced levels, the ones its rule drops.
pub const ADVANCED_LEVELS: [u8; 2] = [8, 11];
/// The game's highest Physics Quality, Advanced Fast, which bounds the setting's jump table.
const HIGHEST_LEVEL: u8 = 11;

/// The two places the drop happens, each with the two places its paths continue at.
#[derive(Debug, PartialEq, Eq)]
pub struct LevelHoldSites {
    /// In the physics step, reached while the world's flag is set: `mov eax, [rsi + 0x330]`, the world's level.
    pub world_read: Site,
    /// Right after the read: the game's test of the level, which leads to the drop at 8 or 11.
    pub world_drop: Site,
    /// Past the drop, where a world at any other level continues.
    pub world_skip: Site,
    /// In the game tick, after the flag is read and cleared: `cmp esi, 0xb; ja skip`, with the stored setting in esi.
    pub setting_check: Site,
    /// The game's drop of the setting at 8 or 11: "Physics hung!", the notice and the store of the lower level.
    pub setting_drop: Site,
    /// Where a setting at any other level goes: on to the next world.
    pub setting_skip: Site,
}

/// What a drop site's stub needs: the level's load, which it re-executes unchanged (it has no RIP-relative operand),
/// and the 32-bit register holding the level afterwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelCheck<'a> {
    pub load: &'a [u8],
    pub register: u8,
}

const MOV_R32_RM32: u8 = 0x8b;
const MOD_DISP32: u8 = 0b10;
const MOD_REGISTER: u8 = 0b11;
const RM_SIB: u8 = 0b100;
const WORLD_READ_LEN: usize = 6;
const GROUP1_IMM8: u8 = 0x83;
const CMP_DIGIT: u8 = 7;
const JA_REL32: [u8; 2] = [0x0f, 0x87];
const SETTING_CHECK_LEN: usize = 9;
// The registers the stubs (`hooks::physics_level::thunk`) overwrite before they re-execute the load or jump to the
// drop, and the one the world's stub reads the step's ring through after the load.
const RAX: u8 = 0;
const RCX: u8 = 1;
const RBX: u8 = 3;

impl LevelHoldSites {
    /// `mov r32, [base + disp32]` (6 bytes, no SIB), leaving the level in r32. The stub re-executes the load after
    /// using rax and rcx, so a base of either, or of r32 itself, is refused. It reads the ring through rbx after the
    /// load, so ebx as r32 is refused too.
    pub fn world_check(&self) -> Option<LevelCheck<'_>> {
        let bytes = &self.world_read.bytes[..];
        let [opcode, modrm, ..] = *bytes else {
            return None;
        };
        let (register, base) = ((modrm >> 3) & 7, modrm & 7);
        let shape = bytes.len() == WORLD_READ_LEN
            && opcode == MOV_R32_RM32
            && modrm >> 6 == MOD_DISP32
            && base != RM_SIB
            && ![RAX, RCX, register].contains(&base)
            && register != RBX;
        shape.then_some(LevelCheck {
            load: bytes,
            register,
        })
    }

    /// `cmp r32, 0xb` and `ja rel32` (9 bytes), with the level already in r32. The stub uses rax before the drop,
    /// which takes the level from r32, so eax is refused.
    pub fn setting_check(&self) -> Option<LevelCheck<'_>> {
        let bytes = &self.setting_check.bytes[..];
        let [opcode, modrm, highest, ja @ ..] = bytes else {
            return None;
        };
        let shape = bytes.len() == SETTING_CHECK_LEN
            && *opcode == GROUP1_IMM8
            && modrm >> 6 == MOD_REGISTER
            && (modrm >> 3) & 7 == CMP_DIGIT
            && *highest == HIGHEST_LEVEL
            && ja[..2] == JA_REL32
            && modrm & 7 != RAX;
        shape.then_some(LevelCheck {
            load: &[],
            register: modrm & 7,
        })
    }

    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 6] {
        [
            ("world level read", &self.world_read),
            ("world drop", &self.world_drop),
            ("world skip", &self.world_skip),
            ("setting check", &self.setting_check),
            ("setting drop", &self.setting_drop),
            ("setting skip", &self.setting_skip),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::stored_exe::stored;

    fn sites(world: Vec<u8>, setting: Vec<u8>) -> LevelHoldSites {
        let site = |bytes| Site { rva: 0, bytes };
        LevelHoldSites {
            world_read: site(world),
            world_drop: site(Vec::new()),
            world_skip: site(Vec::new()),
            setting_check: site(setting),
            setting_drop: site(Vec::new()),
            setting_skip: site(Vec::new()),
        }
    }

    // mov eax, [rsi + 0x330]; mov edi, [rbx + 0x330]; cmp esi, 0xb + ja; cmp ecx, 0xb + ja.
    const READ_EAX: [u8; 6] = [0x8b, 0x86, 0x30, 0x03, 0x00, 0x00];
    const READ_EDI: [u8; 6] = [0x8b, 0xbb, 0x30, 0x03, 0x00, 0x00];
    const CHECK_ESI: [u8; 9] = [0x83, 0xfe, 0x0b, 0x0f, 0x87, 0x40, 0x01, 0x00, 0x00];
    const CHECK_ECX: [u8; 9] = [0x83, 0xf9, 0x0b, 0x0f, 0x87, 0x00, 0x00, 0x00, 0x00];

    #[test]
    fn a_site_of_the_known_shape_gives_its_load_and_the_levels_register() {
        for (world, setting, world_register, setting_register) in
            [(READ_EAX, CHECK_ESI, 0, 6), (READ_EDI, CHECK_ECX, 7, 1)]
        {
            let found = sites(world.to_vec(), setting.to_vec());
            assert_eq!(
                found.world_check(),
                Some(LevelCheck {
                    load: &world,
                    register: world_register
                })
            );
            assert_eq!(
                found.setting_check(),
                Some(LevelCheck {
                    load: &[],
                    register: setting_register
                })
            );
        }
    }

    #[test]
    fn a_site_of_another_shape_gives_no_check() {
        let with = |bytes: &[u8], at: usize, byte: u8| {
            let mut changed = bytes.to_vec();
            changed[at] = byte;
            changed
        };
        for (world, setting) in [
            // mov from a SIB address; cmp with 8, not 0xb.
            (with(&READ_EAX, 1, 0x84), with(&CHECK_ESI, 2, 8)),
            // mov with a disp8; jae, not ja.
            (with(&READ_EAX, 1, 0x46), with(&CHECK_ESI, 4, 0x83)),
            // a store, not a load; cmp of memory, not a register.
            (with(&READ_EAX, 0, 0x89), with(&CHECK_ESI, 1, 0x7e)),
            (READ_EAX[..5].to_vec(), CHECK_ESI[..8].to_vec()),
            (Vec::new(), Vec::new()),
            // Registers the stubs overwrite: mov eax, [rax + ..]; cmp eax, 0xb.
            (with(&READ_EAX, 1, 0x80), with(&CHECK_ESI, 1, 0xf8)),
            // mov eax, [rcx + ..]; mov esi, [rsi + ..].
            (with(&READ_EAX, 1, 0x81), Vec::new()),
            (with(&READ_EAX, 1, 0xb6), Vec::new()),
            // mov ebx, [rsi + ..]: the ring is read through rbx after the load.
            (with(&READ_EAX, 1, 0x9e), Vec::new()),
        ] {
            let found = sites(world, setting);
            assert_eq!(found.world_check(), None);
            assert_eq!(found.setting_check(), None);
        }
    }

    // The world's level offset, as the step reads it.
    const LEVEL: [u8; 4] = 0x330_u32.to_le_bytes();

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn the_world_read_loads_the_level_into_eax_before_the_games_test_of_it() {
        for exe in stored() {
            let sites = exe.level_hold();
            let site = &sites.world_read;
            assert_eq!(site.bytes[..2], [0x8b, 0x86], "{}", exe.version);
            assert_eq!(site.bytes[2..], LEVEL, "{}", exe.version);
            assert_eq!(sites.world_drop.rva, site.rva + 6, "{}", exe.version);
            assert!(sites.world_check().is_some(), "{}", exe.version);
        }
    }

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn the_setting_check_jumps_past_the_drop_to_its_skip() {
        for exe in stored() {
            let sites = exe.level_hold();
            let site = &sites.setting_check;
            assert_eq!(site.bytes[..3], [0x83, 0xfe, 0x0b], "{}", exe.version);
            let rel32 = i32::from_le_bytes(site.bytes[5..9].try_into().expect("4 bytes"));
            let skip = (site.rva + 9).wrapping_add_signed(rel32);
            assert_eq!(skip, sites.setting_skip.rva, "{}", exe.version);
            assert!(sites.setting_check().is_some(), "{}", exe.version);
        }
    }
}
