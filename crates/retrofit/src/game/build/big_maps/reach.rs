//! The editor's own draw distance: where the ground and object windows read how far they reach, and the object
//! window's two calls.
//!
//! The ground window takes its count of 736 m regions per side from a table with one entry per graphics level. It
//! puts every region of that square into a 100-slot list on its stack, sorts the list by distance and walks it to
//! load them. The count is odd, the centre region and as many out each way, so 9 x 9 fits the list and 11 x 11
//! already overflows it. The object window reads its squared radii (four object sizes per level) and the number of
//! cells it walks per side from two tables indexed by the level. Nothing else reads these tables.

use crate::game::build::Site;

#[derive(Debug, PartialEq, Eq)]
pub struct ReachSites {
    /// `movdqa xmm0, [rip + disp32]`, which copies the four region counts onto the window's stack. rdi holds the
    /// ground's part.
    pub regions_load: Site,
    /// `lea edx, [rdi + 1]; cmp edx, 100; jb store`: the region count so far (edi) checked against the list's slots.
    /// The store (`GAME_STORE_*`) is `STORE_BRANCH` past the site's end; a region that does not fit falls through to
    /// the code right at the end.
    pub list_store: Site,
    /// The sort's arguments: `lea rdx, [rbp - 0x40]; lea rdx, [rdx + r8*8]; lea r9, [rbp - 0x50]; lea rcx, [rbp -
    /// 0x40]`.
    pub list_sort: Site,
    /// `lea r15, [rbp - 0x40]; mov r13, [rbp - 0x70]`, the start of the walk.
    pub list_walk: Site,
    /// `lea rsi, [rdi + 0xc4088]`: the first instruction after the walk.
    pub list_release: Site,
    /// `comiss xmm0, [rcx + rax*8 + disp32]` with the image base in rcx: the first read of the radii.
    pub radii_read: Site,
    /// `mov r9d, [rax + r15*4 + disp32]` with the image base in rax: the read of the cell count.
    pub cells_read: Site,
    /// The object window's call in the surface's job body.
    pub windows_call: Site,
    /// The object window's call in the surface's immediate re-centre.
    pub centre_now_call: Site,
}

// The list sites' instructions, one constant each; a site has the expected shape when its bytes are these, end to
// end. They are declared separately and out of the game's order so that no run of game code appears in the source
// (`the_repository_holds_none_of_the_games_code`).

/// `lea edx, [rdi + 1]`: the region count including this one.
const LEA_EDX_NEXT: &[u8] = &[0x8d, 0x57, 0x01];
/// `cmp edx, GAME_LIST_SLOTS`.
const CMP_EDX_SLOTS: &[u8] = &[0x83, 0xfa, GAME_LIST_SLOTS as u8];
/// `jb` to the store, `STORE_BRANCH` ahead.
const JB_STORE: &[u8] = &[0x72, STORE_BRANCH as u8];
const LIST_STORE: [&[u8]; 3] = [LEA_EDX_NEXT, CMP_EDX_SLOTS, JB_STORE];
/// How far past the end of the store check its `jb` lands.
pub const STORE_BRANCH: usize = 0x29;
/// The game's store of a region into the list: `GAME_STORE_LEN` bytes from `mov ecx, edi` to `mov edi, edx`, after
/// which the window carries on.
pub const GAME_STORE_LEN: usize = 13;
pub const GAME_STORE_FIRST: [u8; 2] = [0x8b, 0xcf];
pub const GAME_STORE_LAST: [u8; 2] = [0x8b, 0xfa];

/// `lea rcx, [rbp - 0x40]`: the list, the sort's first argument.
const LEA_RCX_LIST: &[u8] = &[0x48, 0x8d, 0x4d, 0xc0];
/// `lea rdx, [rdx + r8*8]`: the list's end.
const LEA_RDX_END: &[u8] = &[0x4a, 0x8d, 0x14, 0xc2];
/// `lea r9, [rbp - 0x50]`: the sort's key.
const LEA_R9_KEY: &[u8] = &[0x4c, 0x8d, 0x4d, 0xb0];
/// `lea rdx, [rbp - 0x40]`: the list.
const LEA_RDX_LIST: &[u8] = &[0x48, 0x8d, 0x55, 0xc0];
const LIST_SORT: [&[u8]; 4] = [LEA_RDX_LIST, LEA_RDX_END, LEA_R9_KEY, LEA_RCX_LIST];

/// `mov r13, [rbp - 0x70]`.
const MOV_R13_KEPT: &[u8] = &[0x4c, 0x8b, 0x6d, 0x90];
/// `lea r15, [rbp - 0x40]`: the walk's start.
const LEA_R15_LIST: &[u8] = &[0x4c, 0x8d, 0x7d, 0xc0];
const LIST_WALK: [&[u8]; 2] = [LEA_R15_LIST, MOV_R13_KEPT];

/// `lea rsi, [rdi + 0xc4088]`.
const LEA_RSI_LOADED: &[u8] = &[0x48, 0x8d, 0xb7, 0x88, 0x40, 0x0c, 0x00];
const LIST_RELEASE: [&[u8]; 1] = [LEA_RSI_LOADED];

const MOVDQA_XMM0_RIP: [u8; 4] = [0x66, 0x0f, 0x6f, 0x05];
const COMISS_RADII: [u8; 4] = [0x0f, 0x2f, 0x84, 0xc1];
const MOV_CELLS: [u8; 4] = [0x46, 0x8b, 0x8c, 0xb8];

/// Slots in the ground's list on the window's stack.
pub const GAME_LIST_SLOTS: u32 = 100;
/// A region's side in metres (the window's `imul ..., 0x2e0`).
pub const REGION_METRES: i32 = 736;
/// The graphics levels the tables cover, and the object sizes each level has a radius for.
pub const LEVELS: usize = 4;
pub const SIZES: usize = 4;

/// The tables' RVAs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReachTables {
    /// Four i32, one per level: the ground's regions per side.
    pub regions_rva: u32,
    /// `LEVELS` x `SIZES` f32: the objects' squared radii, small to huge, one row per level.
    pub radii_rva: u32,
    /// Four i32, one per level: the cells per side the object window walks.
    pub cells_rva: u32,
    /// The object window, the target of both calls.
    pub window_rva: u32,
}

impl ReachSites {
    /// The tables, if every site still has the shape the hooks are written for.
    pub fn tables(&self) -> Option<ReachTables> {
        let list: [(&Site, &[&[u8]]); 4] = [
            (&self.list_store, &LIST_STORE),
            (&self.list_sort, &LIST_SORT),
            (&self.list_walk, &LIST_WALK),
            (&self.list_release, &LIST_RELEASE),
        ];
        if list
            .iter()
            .any(|(site, instructions)| site.bytes != instructions.concat())
        {
            return None;
        }
        let load = displacement_after(&self.regions_load, &MOVDQA_XMM0_RIP)?;
        Some(ReachTables {
            regions_rva: self
                .regions_load
                .rva
                .checked_add(self.regions_load.bytes.len() as u32)?
                .checked_add_signed(load)?,
            radii_rva: u32::try_from(displacement_after(&self.radii_read, &COMISS_RADII)?).ok()?,
            cells_rva: u32::try_from(displacement_after(&self.cells_read, &MOV_CELLS)?).ok()?,
            window_rva: Some(self.windows_call.call_target()?)
                .filter(|&window| self.centre_now_call.call_target() == Some(window))?,
        })
    }

    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 9] {
        [
            ("ground regions load", &self.regions_load),
            ("ground list store", &self.list_store),
            ("ground list sort", &self.list_sort),
            ("ground list walk", &self.list_walk),
            ("ground list release", &self.list_release),
            ("assets radii read", &self.radii_read),
            ("assets cells read", &self.cells_read),
            ("surface windows assets call", &self.windows_call),
            ("surface centre now assets call", &self.centre_now_call),
        ]
    }

    /// Empty sites, for tests that need a `BigMapsSites` but not these.
    #[cfg(test)]
    pub fn none() -> Self {
        let none = || Site {
            rva: 0,
            bytes: Vec::new(),
        };
        Self {
            regions_load: none(),
            list_store: none(),
            list_sort: none(),
            list_walk: none(),
            list_release: none(),
            radii_read: none(),
            cells_read: none(),
            windows_call: none(),
            centre_now_call: none(),
        }
    }
}

// The disp32 that ends `site`'s eight bytes, if they start with `prefix`.
fn displacement_after(site: &Site, prefix: &[u8; 4]) -> Option<i32> {
    let rest = site.bytes.strip_prefix(prefix)?;
    let displacement: [u8; 4] = rest.try_into().ok()?;
    Some(i32::from_le_bytes(displacement))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::stored_exe::stored;

    fn shaped() -> ReachSites {
        let site = |rva: u32, bytes: &[u8]| Site {
            rva,
            bytes: bytes.to_vec(),
        };
        ReachSites {
            regions_load: site(0x1000, &[0x66, 0x0f, 0x6f, 0x05, 0x10, 0x00, 0x00, 0x00]),
            list_store: site(0x1100, &LIST_STORE.concat()),
            list_sort: site(0x1200, &LIST_SORT.concat()),
            list_walk: site(0x1300, &LIST_WALK.concat()),
            list_release: site(0x1400, &LIST_RELEASE.concat()),
            radii_read: site(0x1500, &[0x0f, 0x2f, 0x84, 0xc1, 0x50, 0x34, 0x12, 0x00]),
            cells_read: site(0x1600, &[0x46, 0x8b, 0x8c, 0xb8, 0x90, 0x34, 0x12, 0x00]),
            windows_call: site(0x1700, &[0xe8, 0xfb, 0x08, 0, 0]),
            centre_now_call: site(0x1800, &[0xe8, 0xfb, 0x07, 0, 0]),
        }
    }

    #[test]
    fn the_tables_lie_where_the_reads_point() {
        assert_eq!(
            shaped().tables(),
            Some(ReachTables {
                regions_rva: 0x1000 + 8 + 0x10,
                radii_rva: 0x0012_3450,
                cells_rva: 0x0012_3490,
                window_rva: 0x2000,
            })
        );
    }

    #[test]
    fn calls_that_reach_two_windows_have_no_tables() {
        let mut sites = shaped();
        sites.centre_now_call.bytes[1] ^= 1;
        assert_eq!(sites.tables(), None);
        let mut sites = shaped();
        sites.windows_call.bytes[0] = 0xe9;
        assert_eq!(sites.tables(), None, "a jump, no call");
    }

    #[test]
    fn any_other_shape_has_no_tables() {
        let changes: [fn(&mut ReachSites) -> &mut Site; 7] = [
            |sites| &mut sites.regions_load,
            |sites| &mut sites.list_store,
            |sites| &mut sites.list_sort,
            |sites| &mut sites.list_walk,
            |sites| &mut sites.list_release,
            |sites| &mut sites.radii_read,
            |sites| &mut sites.cells_read,
        ];
        for (index, change) in changes.iter().enumerate() {
            let mut sites = shaped();
            change(&mut sites).bytes[0] ^= 1;
            assert_eq!(sites.tables(), None, "site {index}");
            let mut sites = shaped();
            change(&mut sites).bytes.push(0x90);
            assert_eq!(sites.tables(), None, "site {index} longer");
        }
        let mut negative = shaped();
        negative.radii_read.bytes[7] = 0x80;
        assert_eq!(negative.tables(), None, "a radii table below the image");
    }

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn each_build_has_the_shapes_and_the_same_tables() {
        for exe in stored() {
            let tables = (exe.big_maps().reach.as_ref())
                .ok()
                .and_then(ReachSites::tables)
                .expect("the game's shape");
            assert_eq!(
                (tables.regions_rva, tables.radii_rva, tables.cells_rva),
                (0x0177_f4f0, 0x019f_fcc0, 0x019f_fd00),
                "{}",
                exe.version
            );
        }
    }
}
