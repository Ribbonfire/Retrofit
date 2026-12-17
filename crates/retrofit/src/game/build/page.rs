//! Where Retrofit's rows join the Gameplay page of the game's options: right after the page pushes the Physics Quality
//! row, through the page's own functions, so they appear under that row. Each row class has its own sites
//! (`OnOffRowSites`, `ReadoutRowSites`); the ones here are what every row needs from the page.

use super::Site;

#[derive(Debug, PartialEq, Eq)]
pub struct PageRowSites {
    /// `call push` with the physics row (`rdx` = &page.physics_row): the last thing the in-game part of the page
    /// does, so a row added right after it stands under Physics Quality.
    pub physics_row_push: Site,
    /// `lea rcx, [r13 + rows]`, the page's row vector, the push's first argument.
    pub rows_address: Site,
    /// `lea rcx, [r13 + stack]`, the page's stack of row slots, which the next row's slot is taken from.
    pub slot_address: Site,
    pub functions: RowFunctionSites,
}

/// What a page of the options adds a row with, the same functions for every page.
#[derive(Debug, PartialEq, Eq)]
pub struct RowFunctionSites {
    /// `push(rows, &shared_ptr)`: the vector's push_back of a copy.
    pub push: Site,
    /// `stack_add(stack) -> slot`: the widget a new row is built in, stacked under the last one.
    pub stack_add: Site,
    /// `release(&shared_ptr)`: the shared pointer's decrement.
    pub release: Site,
    /// The game's `operator new`, which a row's destructor's `operator delete` pairs with.
    pub alloc: Site,
}

/// Where a row of one of the game's row classes keeps its `std::function`: the On/Off row's offsets are read from its
/// constructor (`OnOffRowSites::callback_offsets`), the dropdown row's are pinned by digests (`DROPDOWN_CALLBACK`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallbackOffsets {
    /// The storage's offset in the row.
    pub storage: usize,
    /// The impl pointer's offset in the storage, which is also the storage's size.
    pub pointer: usize,
}

// The instruction shapes the offsets are read from.
const LEA_RCX_R13_DISP32: [u8; 3] = [0x49, 0x8d, 0x8d];
const LEA_RCX_R13_DISP8: [u8; 3] = [0x49, 0x8d, 0x4d];

/// A displacement the CPU sign-extends, as an offset into the object: a negative one addresses before the object's
/// start, which no member of it lies at.
pub(super) fn member_offset(displacement: i32) -> Option<usize> {
    usize::try_from(displacement).ok()
}

/// The displacement of the `lea` at `site`, one that starts with `opcode`, as an offset into the object it addresses.
pub(super) fn lea_offset(site: &Site, opcode: [u8; 3]) -> Option<usize> {
    let displacement = match *site.bytes.strip_prefix(&opcode)? {
        [displacement] => i32::from(displacement as i8),
        [a, b, c, d] => i32::from_le_bytes([a, b, c, d]),
        _ => return None,
    };
    member_offset(displacement)
}

impl PageRowSites {
    /// The row vector's offset in the page.
    pub fn rows_offset(&self) -> Option<usize> {
        lea_offset(&self.rows_address, LEA_RCX_R13_DISP32)
    }

    /// The slot stack's offset in the page.
    pub fn slot_offset(&self) -> Option<usize> {
        lea_offset(&self.slot_address, LEA_RCX_R13_DISP8)
    }

    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 7] {
        [
            ("physics row push call", &self.physics_row_push),
            ("page rows address", &self.rows_address),
            ("page stack address", &self.slot_address),
            ("row push", &self.functions.push),
            ("stack add", &self.functions.stack_add),
            ("row release", &self.functions.release),
            ("game allocator", &self.functions.alloc),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::stored_exe::stored;

    // Page sites with the given offset instructions and nothing else.
    fn page_sites(rows: &[u8], slot: &[u8]) -> PageRowSites {
        let site = |bytes: &[u8]| Site {
            rva: 0,
            bytes: bytes.to_vec(),
        };
        PageRowSites {
            physics_row_push: site(&[]),
            rows_address: site(rows),
            slot_address: site(slot),
            functions: RowFunctionSites {
                push: site(&[]),
                stack_add: site(&[]),
                release: site(&[]),
                alloc: site(&[]),
            },
        }
    }

    #[test]
    fn an_offset_is_read_sign_extended_and_one_before_the_page_is_refused() {
        let forward = page_sites(
            &[0x49, 0x8d, 0x8d, 0x40, 0x01, 0, 0],
            &[0x49, 0x8d, 0x4d, 0x7f],
        );
        assert_eq!(forward.rows_offset(), Some(0x140));
        assert_eq!(forward.slot_offset(), Some(0x7f));
        let backward = page_sites(
            &[0x49, 0x8d, 0x8d, 0xc0, 0xfe, 0xff, 0xff],
            &[0x49, 0x8d, 0x4d, 0x80],
        );
        assert_eq!(backward.rows_offset(), None, "-0x140");
        assert_eq!(backward.slot_offset(), None, "-0x80");
        let other = page_sites(
            &[0x48, 0x8d, 0x8d, 0x40, 0x01, 0, 0],
            &[0x49, 0x8d, 0x4e, 0x30],
        );
        assert_eq!(other.rows_offset(), None, "rcx from rbp");
        assert_eq!(other.slot_offset(), None, "rcx from r14");
    }

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn the_page_offsets_are_read_from_its_build() {
        for exe in stored() {
            let page = exe.page_rows();
            assert_eq!(page.rows_offset(), Some(0x140), "{}", exe.version);
            assert_eq!(page.slot_offset(), Some(0x30), "{}", exe.version);
        }
    }

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn the_push_call_takes_the_rows_address_right_before_it_and_the_next_rows_slot_comes_after_it()
    {
        for exe in stored() {
            let page = exe.page_rows();
            let push = &page.physics_row_push;
            assert_eq!(
                push.call_target(),
                Some(page.functions.push.rva),
                "{}",
                exe.version
            );
            // So rcx holds the page's rows when the call is made, and the page is rcx less their offset.
            assert_eq!(
                page.rows_address.rva + page.rows_address.bytes.len() as u32,
                push.rva,
                "{}",
                exe.version
            );
            // A few bytes after the push: the game sets r12d between them.
            let gap = page.slot_address.rva.checked_sub(push.rva + 5);
            assert!(gap.is_some_and(|gap| gap < 0x10), "{} {gap:?}", exe.version);
        }
    }
}
