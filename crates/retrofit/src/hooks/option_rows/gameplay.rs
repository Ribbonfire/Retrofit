//! The Gameplay page. The call that pushes the Physics Quality row is retargeted to `push_then_add`, which lets the
//! game push its row and then adds the physics level and speed-up rows, so they sit right under it in the game's
//! layout. The page builds that part behind its own check, so the rows appear only where Physics Quality does: on the
//! host. A joining client's page gets its own rows (`client`).

pub(crate) mod client;

use std::ffi::c_void;
use std::sync::OnceLock;

use super::{AddFn, Page, PageError, PushFn, Row, RowAdds, SharedPtr, address};
use crate::game::build::PageRowSites;
use crate::game::image::Image;
use crate::module::Pinned;
use crate::patch::call;

static ADDED: RowAdds<2> = RowAdds::new([Row::Level, Row::SpeedUp]);
// Set before the push call is retargeted.
static PAGE: OnceLock<Page> = OnceLock::new();

/// Registers `row`, whose `add` then runs each time the page is built, after the rows listed before it. The first row
/// registered retargets the page's push call. Returns the reason when the rows cannot be added.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs the push call yet
/// (`call::retarget`): the load is early, before the game builds any menu.
pub(crate) unsafe fn add_row(
    _pinned: &Pinned,
    image: &Image,
    sites: &PageRowSites,
    row: Row,
    add: AddFn,
) -> Result<(), String> {
    ADDED.claim(row, add, || {
        // SAFETY: the caller's contract.
        unsafe { retarget(image, sites) }.map_err(|error| error.to_string())
    })
}

// Sets PAGE, then points the physics row's push call at `push_then_add`. Runs once, as ADDED's retarget.
//
// # Safety
// As for `add_row`.
unsafe fn retarget(image: &Image, sites: &PageRowSites) -> Result<(), PageError> {
    let functions = &sites.functions;
    let page = Page::at(image, functions, sites.rows_offset(), sites.slot_offset())?;
    let push = address(image, &functions.push)?;
    let site = address(image, &sites.physics_row_push)?;
    PAGE.set(page)
        .unwrap_or_else(|_| unreachable!("PAGE is set once, before the one retarget"));
    let detour: PushFn = push_then_add;
    // SAFETY: the verified call in the exe's code, which stays loaded; no thread runs it yet (the caller's contract);
    // the detour takes the push's arguments.
    unsafe { call::retarget(site as *mut u8, push, detour as usize) }
        .map_err(|error| PageError::Call("physics row's push call", error))
}

// # Safety
// Called from the physics row's push call, with the push's arguments, on the thread building the page.
unsafe extern "C" fn push_then_add(rows: *mut c_void, shared: *const SharedPtr) {
    // The detour runs only once PAGE is set.
    let page = PAGE.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the caller's contract.
    unsafe { push_then(page, rows, shared, &ADDED) }
}

// # Safety
// As for `push_then_add`, and `page` holds the game's functions and offsets (`retarget`).
unsafe fn push_then<const N: usize>(
    page: &Page,
    rows: *mut c_void,
    shared: *const SharedPtr,
    added: &RowAdds<N>,
) {
    // SAFETY: the game's own call with its original arguments, then the caller's contract.
    unsafe {
        (page.push)(rows, shared);
        added.add_all(page, rows);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Event, GAMES, GAMES_ROW, Seen, add_level, add_readout, events};
    use super::*;
    use crate::hooks::option_rows::test_page::{PageCall, fake_page, page_memory};

    #[test]
    fn the_games_push_goes_first_then_our_rows() {
        let added = RowAdds::new([Row::Level, Row::Readout]);
        for (row, add) in [
            (Row::Level, add_level as AddFn),
            (Row::Readout, add_readout),
        ] {
            assert!(added.claim(row, add, || Ok(())).is_ok());
        }
        let (_memory, rows) = page_memory();
        // SAFETY: fakes of the game's functions over a stand-in page.
        unsafe { push_then(&fake_page::<Seen>(), rows, &GAMES, &added) };
        assert_eq!(
            events(),
            [
                Event::Page(PageCall::Push(GAMES_ROW)),
                Event::Added(Row::Level),
                Event::Added(Row::Readout)
            ]
        );
    }
}
