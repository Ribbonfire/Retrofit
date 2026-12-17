//! The Display page. The performance readout row and then the community skins row are added just before the page fits
//! its scroll bar (`fitted`), so they come last, under the game's GUI settings. The game gives a joining client this
//! page but no Gameplay page; Retrofit adds that one itself (`gameplay::client`).

use std::ffi::c_void;

use super::fitted::FittedRows;
use super::{AddFn, Row};
use crate::game::build::FittedPageSites;
use crate::game::image::Image;
use crate::module::Pinned;

static ROWS: FittedRows<2> = FittedRows::new([Row::Readout, Row::Skins]);

/// Registers `row`, whose `add` then runs each time the page is built. Returns the reason when the row cannot be
/// added.
///
/// # Safety
/// As for `FittedRows::add`.
pub(crate) unsafe fn add_row(
    _pinned: &Pinned,
    image: &Image,
    sites: &FittedPageSites,
    row: Row,
    add: AddFn,
) -> Result<(), String> {
    // SAFETY: the caller's contract.
    unsafe {
        ROWS.add(
            image,
            sites,
            (row, add),
            add_then_fit,
            "Display page's fit call",
        )
    }
}

// # Safety
// Called from the page's fit call with the page, on the thread building it.
unsafe extern "C" fn add_then_fit(page: *mut c_void) {
    // SAFETY: the caller's contract.
    unsafe { ROWS.add_then_fit(page) }
}
