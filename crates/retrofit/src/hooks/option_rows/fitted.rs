//! A page whose build ends by fitting its scroll bar to the rows it made (Display). That call is retargeted to a
//! detour that first adds our rows, so they come last on the page, and then fits the page as the game would.

use std::ffi::c_void;
use std::mem;
use std::sync::OnceLock;

use super::{AddFn, Page, PageError, Row, RowAdds, address};
use crate::game::build::FittedPageSites;
use crate::game::image::Image;
use crate::patch::call;

/// `fit(page)`.
pub(super) type FitFn = unsafe extern "C" fn(*mut c_void);

/// One page's rows, and the page, set when the first row retargets its fit call.
pub(super) struct FittedRows<const N: usize> {
    added: RowAdds<N>,
    page: OnceLock<FittedPage>,
}

impl<const N: usize> FittedRows<N> {
    pub(super) const fn new(rows: [Row; N]) -> Self {
        Self {
            added: RowAdds::new(rows),
            page: OnceLock::new(),
        }
    }

    /// Registers `row`, whose `add` then runs each time the page is built. The first row registered points the page's
    /// fit call at `detour`, which calls `add_then_fit`. When the row cannot be added, returns the reason, naming the
    /// call as `what`.
    ///
    /// # Safety
    /// `image` is the loaded exe in which discovery found `sites`, and no other thread runs the fit call yet
    /// (`call::retarget`): the load is early, before the game builds any menu.
    pub(super) unsafe fn add(
        &'static self,
        image: &Image,
        sites: &FittedPageSites,
        (row, add): (Row, AddFn),
        detour: FitFn,
        what: &'static str,
    ) -> Result<(), String> {
        let retarget = || {
            let site = address(image, &sites.fit_call)?;
            let page = FittedPage::at(image, sites)?;
            let page = self.page.get_or_init(|| page);
            // SAFETY: the caller's contract; the page's verified fit call, and the detour takes the fit's argument.
            unsafe { call::retarget(site as *mut u8, page.fit as usize, detour as usize) }
                .map_err(|error| PageError::Call(what, error))
        };
        (self.added).claim(row, add, || retarget().map_err(|error| error.to_string()))
    }

    /// # Safety
    /// Called from the page's fit call, with the page, on the thread building it.
    pub(super) unsafe fn add_then_fit(&self, page: *mut c_void) {
        // The detour can only run after the page is set.
        let fitted = self.page.get().unwrap_or_else(|| std::process::abort());
        // SAFETY: the caller's contract.
        unsafe { fitted.add_then_fit(page, &self.added) }
    }
}

struct FittedPage {
    page: Page,
    fit: FitFn,
}

impl FittedPage {
    fn at(image: &Image, sites: &FittedPageSites) -> Result<Self, PageError> {
        let fit = address(image, &sites.fit)?;
        Ok(Self {
            page: Page::at(
                image,
                &sites.functions,
                sites.rows_offset(),
                sites.slot_offset(),
            )?,
            // SAFETY: the game function discovery matched against the reference body, of this type.
            fit: unsafe { mem::transmute::<usize, FitFn>(fit) },
        })
    }

    /// # Safety
    /// Called from the page's fit call with the page, on the thread building it; the functions and offsets are the
    /// game's (`at`).
    unsafe fn add_then_fit<const N: usize>(&self, page: *mut c_void, added: &RowAdds<N>) {
        let rows = page.wrapping_byte_add(self.page.rows_offset);
        // SAFETY: the page's row vector, at the offset the page's own code uses; then the game's own call with its
        // original argument.
        unsafe {
            added.add_all(&self.page, rows);
            (self.fit)(page);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Event, Seen, add_readout, events, record};
    use super::*;
    use crate::hooks::option_rows::test_page::{fake_page, page_memory};

    unsafe extern "C" fn fake_fit(page: *mut c_void) {
        record(Event::Fit(page as usize));
    }

    unsafe fn add_at(_page: &Page, rows: *mut c_void) {
        record(Event::AddedTo(rows as usize));
    }

    #[test]
    fn our_row_goes_in_before_the_page_fits_its_scroll_bar() {
        let fitted = FittedPage {
            page: fake_page::<Seen>(),
            fit: fake_fit,
        };
        let (mut memory, rows) = page_memory();
        let page = memory.as_mut_ptr();
        let added = RowAdds::new([Row::Readout]);
        // SAFETY: fakes of the game's functions over a stand-in page.
        unsafe { fitted.add_then_fit(page.cast(), &added) };
        assert_eq!(events(), [Event::Fit(page as usize)], "no row claimed");

        assert_eq!(added.claim(Row::Readout, add_readout, || Ok(())), Ok(()));
        // SAFETY: as above.
        unsafe { fitted.add_then_fit(page.cast(), &added) };
        assert_eq!(
            events(),
            [Event::Added(Row::Readout), Event::Fit(page as usize)]
        );

        let added = RowAdds::new([Row::Readout]);
        assert!(added.claim(Row::Readout, add_at, || Ok(())).is_ok());
        // SAFETY: as above.
        unsafe { fitted.add_then_fit(page.cast(), &added) };
        assert_eq!(
            events(),
            [Event::AddedTo(rows as usize), Event::Fit(page as usize)]
        );
    }
}
