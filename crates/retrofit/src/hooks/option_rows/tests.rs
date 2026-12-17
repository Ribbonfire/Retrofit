use std::cell::RefCell;

use super::*;
use crate::hooks::option_rows::test_page::{
    CONTROL, PageCall, Record, SLOT, SLOT_STACK_OFFSET, fake_page, maker, no_memory, no_slot,
    page_memory,
};

// What the fake page functions and rows saw, per test thread.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Event {
    Page(PageCall),
    Added(Row),
    AddedTo(usize),
    Fit(usize),
}

thread_local! {
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn record(event: Event) {
    EVENTS.with_borrow_mut(|events| events.push(event));
}

pub(super) fn events() -> Vec<Event> {
    EVENTS.take()
}

pub(super) struct Seen;

impl Record for Seen {
    fn page(call: PageCall) {
        record(Event::Page(call));
    }
}

pub(super) const GAMES_ROW: usize = 0x9a3e;
const OUR_ROW: usize = 0x7a11;

pub(super) unsafe fn add_level(_page: &Page, _rows: *mut c_void) {
    record(Event::Added(Row::Level));
}

pub(super) unsafe fn add_readout(_page: &Page, _rows: *mut c_void) {
    record(Event::Added(Row::Readout));
}

unsafe fn add_skins(_page: &Page, _rows: *mut c_void) {
    record(Event::Added(Row::Skins));
}

unsafe fn panicking(_page: &Page, _rows: *mut c_void) {
    panic!("a row that fails");
}

pub(super) const GAMES: SharedPtr = SharedPtr {
    object: GAMES_ROW as *mut c_void,
    control: ptr::null_mut(),
};

// A retarget for a row after the first, which must not run.
fn no_retarget() -> Result<(), String> {
    panic!("the push call is retargeted once, for the first row claimed")
}

#[test]
fn the_first_row_claimed_retargets_the_push_and_each_add_runs_in_its_rows_place() {
    let added = RowAdds::new([Row::Level, Row::Readout]);
    let mut retargeted = false;
    let retarget = || {
        retargeted = true;
        Ok(())
    };
    assert_eq!(added.claim(Row::Readout, add_readout, retarget), Ok(()));
    assert!(retargeted);
    assert_eq!(added.claim(Row::Level, add_level, no_retarget), Ok(()));
    let page = fake_page::<Seen>();
    let (_memory, rows) = page_memory();
    // SAFETY: fakes of the game's functions over a stand-in page.
    unsafe { added.add_all(&page, rows) };
    assert_eq!(
        events(),
        [Event::Added(Row::Level), Event::Added(Row::Readout)],
        "each add in its row's place, whatever the order they were claimed in"
    );
}

#[test]
fn a_row_claimed_twice_is_refused_and_keeps_its_first_add() {
    let added = RowAdds::new([Row::Level, Row::Readout]);
    assert_eq!(added.claim(Row::Level, add_level, || Ok(())), Ok(()));
    assert_eq!(
        added.claim(Row::Level, panicking, no_retarget),
        Err("the row was added before".to_owned())
    );
    let page = fake_page::<Seen>();
    let (_memory, rows) = page_memory();
    // SAFETY: fakes of the game's functions over a stand-in page.
    unsafe { added.add_all(&page, rows) };
    assert_eq!(events(), [Event::Added(Row::Level)]);
}

#[test]
fn a_row_that_is_not_claimed_is_passed_over_and_one_of_another_page_refused() {
    let added = RowAdds::new([Row::Level, Row::Readout]);
    assert_eq!(
        added.claim(Row::Skins, add_skins, no_retarget),
        Err("the page has no such row".to_owned())
    );
    assert!(added.claim(Row::Readout, add_readout, || Ok(())).is_ok());
    let (_memory, rows) = page_memory();
    // SAFETY: fakes of the game's functions over a stand-in page.
    unsafe { added.add_all(&fake_page::<Seen>(), rows) };
    assert_eq!(events(), [Event::Added(Row::Readout)]);
}

#[test]
fn a_failed_retarget_refuses_its_row_and_every_later_one_with_its_reason() {
    let added = RowAdds::new([Row::Level, Row::Readout]);
    let why = "the physics row's push call: not the verified call".to_owned();
    assert_eq!(
        added.claim(Row::Level, add_level, || Err(why.clone())),
        Err(why.clone())
    );
    assert_eq!(
        added.claim(Row::Readout, add_readout, no_retarget),
        Err(why)
    );
    assert_eq!(
        added.claim(Row::Level, add_level, no_retarget),
        Err("the row was added before".to_owned()),
        "a row claimed again is refused as claimed before its retarget's reason"
    );
}

#[test]
fn a_panic_of_a_rows_code_costs_the_page_only_that_row() {
    let page = fake_page::<Seen>();
    let (_memory, rows) = page_memory();
    let added = RowAdds::new([Row::Level, Row::Readout]);
    for (row, add) in [
        (Row::Level, panicking as AddFn),
        (Row::Readout, add_readout),
    ] {
        assert!(added.claim(row, add, || Ok(())).is_ok());
    }
    let ((), lines) = log::capture::lines(|| {
        // SAFETY: as above.
        unsafe { added.add_all(&page, rows) };
    });
    assert_eq!(events(), [Event::Added(Row::Readout)]);
    assert_eq!(
        lines,
        ["physics level: the row's code panicked; the Gameplay page goes on without it"]
    );
}

#[test]
fn a_row_takes_its_slot_from_the_pages_stack_and_its_memory_from_the_games_allocator() {
    let page = fake_page::<Seen>();
    let (memory, rows) = page_memory();
    // SAFETY: as above.
    unsafe {
        assert_eq!(page.slot(rows), Ok(SLOT as *mut c_void));
        assert!(page.alloc(0xa8).is_ok());
    }
    assert_eq!(
        events(),
        [
            Event::Page(PageCall::StackAdd(
                memory.as_ptr() as usize + SLOT_STACK_OFFSET
            )),
            Event::Page(PageCall::Alloc(0xa8))
        ]
    );
    let empty = Page {
        stack_add: no_slot::<Seen>,
        alloc: no_memory::<Seen>,
        ..fake_page::<Seen>()
    };
    // SAFETY: as above.
    unsafe {
        assert_eq!(empty.slot(rows), Err("the page's stack gave no slot"));
        assert_eq!(
            empty.alloc(0xa8),
            Err("the game's allocator gave no memory")
        );
    }
}

#[test]
fn the_page_owns_a_row_through_a_pushed_copy_of_its_shared_pointer() {
    let page = fake_page::<Seen>();
    let (_memory, rows) = page_memory();
    // SAFETY: as above.
    unsafe { page.own(rows, OUR_ROW as *mut c_void, maker::<Seen>) };
    assert_eq!(
        events(),
        [
            Event::Page(PageCall::Maker(OUR_ROW)),
            Event::Page(PageCall::Push(OUR_ROW)),
            Event::Page(PageCall::Release(CONTROL))
        ]
    );
}

#[test]
fn a_saved_click_says_where_and_a_failed_save_says_it_lasts_this_session() {
    assert_eq!(
        saved_line(Row::Level, "keep", Ok(())),
        "physics level: keep from the Gameplay page, saved in retrofit.ini"
    );
    assert_eq!(
        saved_line(Row::Skins, "off", Ok(())),
        "community skins: off from the Display page, saved in retrofit.ini"
    );
    assert_eq!(
        saved_line(Row::SkinsCard, "on", Ok(())),
        "community_skins: on from the MODS panel, saved in retrofit.ini"
    );
    assert_eq!(
        saved_line(
            Row::Readout,
            "simple",
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        ),
        "performance readout: simple from the Display page, for this session only: retrofit.ini could not be \
         written (permission denied)"
    );
}
