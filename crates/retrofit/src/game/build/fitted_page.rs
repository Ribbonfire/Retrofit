//! Where Retrofit's rows join an options page whose build ends by fitting its scroll bar: just before that fit, so the
//! rows come last. The Display page carries the readout's row and the community skins' row, because a joining client
//! has no Gameplay page. Its build is DisplayOptionsMenu's vf1.

use super::page::lea_offset;
use super::{RowFunctionSites, Site};

#[derive(Debug, PartialEq, Eq)]
pub struct FittedPageSites {
    /// `call fit` with the page, the last thing the page's build does.
    pub fit_call: Site,
    /// The `lea` of the page's row vector.
    pub rows_address: Site,
    /// The `lea` of the page's stack of row slots.
    pub slot_address: Site,
    /// `fit(page)`: the scroll bar, by the height of the rows.
    pub fit: Site,
    pub functions: RowFunctionSites,
}

/// `lea rdi, [r13 + rows]` and `lea rcx, [r13 + stack]`; `r13` is the page.
const ROWS_LEA: [u8; 3] = [0x49, 0x8d, 0xbd];
const SLOT_LEA: [u8; 3] = [0x49, 0x8d, 0x4d];

impl FittedPageSites {
    /// The row vector's offset in the page.
    pub fn rows_offset(&self) -> Option<usize> {
        lea_offset(&self.rows_address, ROWS_LEA)
    }

    /// The slot stack's offset in the page.
    pub fn slot_offset(&self) -> Option<usize> {
        lea_offset(&self.slot_address, SLOT_LEA)
    }

    /// Every site of its own, named as a test reports it; the row functions are `PageRowSites`' too.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 4] {
        [
            ("display page fit call", &self.fit_call),
            ("display page rows address", &self.rows_address),
            ("display page stack address", &self.slot_address),
            ("page fit", &self.fit),
        ]
    }
}

#[cfg(test)]
mod tests {
    use crate::game::stored_exe::stored;

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn the_page_is_laid_out_as_the_gameplay_page_and_its_fit_call_reaches_the_fit() {
        for exe in stored() {
            let gameplay = exe.page_rows();
            let page = exe.display_page();
            let version = exe.version;
            assert_eq!(page.rows_offset(), gameplay.rows_offset(), "{version}");
            assert_eq!(page.slot_offset(), gameplay.slot_offset(), "{version}");
            assert_eq!(page.functions, gameplay.functions, "{version}");
            assert_eq!(page.fit_call.call_target(), Some(page.fit.rva), "{version}");
        }
    }
}
