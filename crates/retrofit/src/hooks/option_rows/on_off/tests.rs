use std::cell::{Cell, RefCell};
use std::ptr;

use super::*;
use crate::game::stored_exe::stored;
use crate::hooks::option_rows::test_page::{
    self, CONTROL, PageCall, Record, SLOT, SLOT_STACK_OFFSET, fake_page, no_memory, no_slot,
    page_memory,
};

// What the fake game functions and the fake feature saw, per test thread.
#[derive(Debug, PartialEq, Eq)]
enum Event {
    Page(PageCall),
    Construct {
        slot: usize,
        caption: Vec<u8>,
        key: Vec<u8>,
    },
    SetLook(usize, bool),
    Set(bool),
    Save(PathBuf),
}

thread_local! {
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static ON: Cell<bool> = const { Cell::new(false) };
    static CAN_SET: Cell<bool> = const { Cell::new(true) };
}

fn record(event: Event) {
    EVENTS.with_borrow_mut(|events| events.push(event));
}

fn events() -> Vec<Event> {
    EVENTS.take()
}

struct Seen;

impl Record for Seen {
    fn page(call: PageCall) {
        record(Event::Page(call));
    }
}

const GAME_VTABLE: usize = 0x14d_9910;
const LABEL: &str = "Keep Advanced (Retrofit)";

struct FakeFeature;

impl Feature for FakeFeature {
    const SWITCH: Switch = Switch {
        row: Row::Level,
        key: c"RetrofitKey",
        label: fake_label,
        is_on: fake_is_on,
        set: fake_set,
        save: fake_save,
        closed: None,
    };

    fn maker() -> &'static OnceLock<RowMaker> {
        static MAKER: OnceLock<RowMaker> = OnceLock::new();
        &MAKER
    }
}

// The constructor's effects the row relies on: the strings copied, the class's vptr set, the function left empty.
unsafe extern "C" fn fake_construct(
    row: *mut c_void,
    slot: *mut c_void,
    caption: *const MsvcString,
    key: *const MsvcString,
) -> *mut c_void {
    // SAFETY: the strings `add` passes, alive for the call.
    let (caption, key) = unsafe { ((*caption).bytes().to_vec(), (*key).bytes().to_vec()) };
    record(Event::Construct {
        slot: slot as usize,
        caption,
        key,
    });
    // SAFETY: memory of the row's size from `test_page::alloc`.
    unsafe {
        row.cast::<usize>().write(GAME_VTABLE);
        row.byte_add(0x90).cast::<usize>().write(0);
    }
    row
}

unsafe extern "C" fn fake_set_look(row: *mut c_void, on: bool) {
    record(Event::SetLook(row as usize, on));
}

fn fake_is_on() -> bool {
    ON.get()
}

fn fake_set(on: bool) -> bool {
    record(Event::Set(on));
    if CAN_SET.get() {
        ON.set(on);
    }
    CAN_SET.get()
}

fn fake_save(ini: &Path) {
    record(Event::Save(ini.to_path_buf()));
}

fn fake_label() -> &'static str {
    LABEL
}

fn fake_maker_of_rows() -> RowMaker {
    let vtable = Box::leak(Box::new(RowVtable {
        locator: 0x10c,
        slots: [0xd7, refresh::<FakeFeature> as *const () as usize],
    }));
    RowMaker {
        construct: fake_construct,
        maker: test_page::maker::<Seen>,
        set_look: fake_set_look,
        row_size: 0x98,
        callback_offsets: CallbackOffsets {
            storage: 0x58,
            pointer: 0x38,
        },
        callable: callable::<FakeFeature>(),
        vtable,
        type_info: 0,
        switch: FakeFeature::SWITCH,
        ini: PathBuf::from("retrofit.ini"),
        added: AtomicBool::new(false),
        closed_row: std::sync::Mutex::new((0, 0)),
    }
}

#[test]
fn a_row_is_made_and_pushed_as_the_page_makes_its_own_with_our_callable_and_vtable() {
    let maker = fake_maker_of_rows();
    let (memory, rows) = page_memory();
    // SAFETY: fakes of the game's functions over a stand-in page.
    let label = unsafe { maker.add(&fake_page::<Seen>(), rows) }.expect("added");
    let events = events();
    let Some(Event::Page(PageCall::Maker(row))) = events.get(3) else {
        panic!("the shared pointer is made right after the constructor: {events:?}");
    };
    let row = *row;
    assert_eq!(
        events,
        [
            Event::Page(PageCall::StackAdd(
                memory.as_ptr() as usize + SLOT_STACK_OFFSET
            )),
            Event::Page(PageCall::Alloc(0x98)),
            Event::Construct {
                slot: SLOT,
                caption: LABEL.as_bytes().to_vec(),
                key: b"RetrofitKey".to_vec(),
            },
            Event::Page(PageCall::Maker(row)),
            Event::Page(PageCall::Push(row)),
            Event::Page(PageCall::Release(CONTROL)),
        ],
        "no look before the page's own refresh"
    );
    assert_eq!(label, LABEL);
    // SAFETY: the row `test_page::alloc` made, of 0x98 bytes.
    let word = |offset: usize| unsafe { (row as *const u8).add(offset).cast::<usize>().read() };
    assert_eq!(word(0), maker.vtable.slots.as_ptr() as usize, "our vtable");
    assert_eq!(
        word(0x58),
        ptr::from_ref(maker.callable) as usize,
        "our callable"
    );
    assert_eq!(word(0x60), row, "which knows its row");
    assert_eq!(word(0x90), row + 0x58, "kept in the function's own storage");
}

#[test]
fn a_page_with_no_slot_to_give_gets_no_row() {
    let page = Page {
        stack_add: no_slot::<Seen>,
        ..fake_page::<Seen>()
    };
    let (_memory, rows) = page_memory();
    // SAFETY: as above.
    let added = unsafe { fake_maker_of_rows().add(&page, rows) };
    assert_eq!(added, Err("the page's stack gave no slot"));
    assert_eq!(events().len(), 1, "nothing allocated");
}

#[test]
fn an_allocator_with_no_memory_gets_no_constructor_call() {
    let page = Page {
        alloc: no_memory::<Seen>,
        ..fake_page::<Seen>()
    };
    let (_memory, rows) = page_memory();
    // SAFETY: as above.
    let added = unsafe { fake_maker_of_rows().add(&page, rows) };
    assert_eq!(added, Err("the game's allocator gave no memory"));
    assert!(
        matches!(
            events()[..],
            [
                Event::Page(PageCall::StackAdd(_)),
                Event::Page(PageCall::Alloc(0x98))
            ]
        ),
        "nothing constructed or pushed"
    );
}

#[test]
fn a_label_that_cannot_be_a_string_takes_no_slot() {
    fn with_nul() -> &'static str {
        "Keep\0Advanced"
    }
    let maker = RowMaker {
        switch: Switch {
            label: with_nul,
            ..FakeFeature::SWITCH
        },
        ..fake_maker_of_rows()
    };
    let (_memory, rows) = page_memory();
    // SAFETY: as above.
    let added = unsafe { maker.add(&fake_page::<Seen>(), rows) };
    assert_eq!(added, Err("the label holds a NUL"));
    assert_eq!(events(), [], "the page was not asked for a slot");
}

#[test]
fn the_first_row_is_said_once_and_a_row_left_out_says_why_each_time() {
    let maker = fake_maker_of_rows();
    let (_memory, rows) = page_memory();
    let first_line = format!("physics level: the row \"{LABEL}\" stands on the Gameplay page");
    for expected in [vec![first_line], Vec::new()] {
        // SAFETY: as above.
        let ((), lines) =
            log::capture::lines(|| unsafe { maker.add_logged(&fake_page::<Seen>(), rows) });
        assert!(
            matches!(
                events().last(),
                Some(Event::Page(PageCall::Release(CONTROL)))
            ),
            "a row each time"
        );
        assert_eq!(lines, expected);
    }
    let empty = Page {
        stack_add: no_slot::<Seen>,
        ..fake_page::<Seen>()
    };
    // SAFETY: as above.
    let ((), lines) = log::capture::lines(|| unsafe { maker.add_logged(&empty, rows) });
    assert_eq!(
        lines,
        ["physics level: no row on the Gameplay page this time, the page's stack gave no slot"]
    );
    assert!(
        matches!(events()[..], [Event::Page(PageCall::StackAdd(_))]),
        "nothing past the slot"
    );
}

#[test]
fn the_page_refresh_shows_the_feature_as_it_is() {
    let maker = fake_maker_of_rows();
    let row = 0x7700 as *mut c_void;
    for on in [false, true] {
        ON.set(on);
        // SAFETY: fakes; the row is never read.
        unsafe { maker.show(row) };
        assert_eq!(events(), [Event::SetLook(0x7700, on)]);
    }
}

#[test]
fn a_click_sets_shows_and_saves_the_feature_and_a_click_on_the_shown_button_saves_nothing() {
    let maker = fake_maker_of_rows();
    let row = 0x7700 as *mut c_void;
    ON.set(false);
    CAN_SET.set(true);
    let ini = PathBuf::from("retrofit.ini");
    // SAFETY: fakes; the row is never read.
    unsafe { maker.click(row, true) };
    assert_eq!(
        events(),
        [
            Event::Set(true),
            Event::SetLook(0x7700, true),
            Event::Save(ini.clone()),
        ]
    );
    // SAFETY: as above.
    unsafe { maker.click(row, true) };
    assert_eq!(events(), [Event::SetLook(0x7700, true)], "On again");
    // SAFETY: as above.
    unsafe { maker.click(row, false) };
    assert_eq!(
        events(),
        [
            Event::Set(false),
            Event::SetLook(0x7700, false),
            Event::Save(ini),
        ]
    );
}

#[test]
fn a_feature_that_cannot_be_set_is_shown_as_it_is_and_not_saved() {
    let maker = fake_maker_of_rows();
    ON.set(false);
    CAN_SET.set(false);
    // SAFETY: fakes; the row is never read.
    unsafe { maker.click(0x7700 as *mut c_void, true) };
    CAN_SET.set(true);
    assert_eq!(events(), [Event::Set(true), Event::SetLook(0x7700, false)]);
}

#[test]
fn the_callable_and_the_refresh_reach_their_features_own_row_and_switch() {
    assert!(FakeFeature::maker().set(fake_maker_of_rows()).is_ok());
    ON.set(false);
    let callable = callable::<FakeFeature>();
    let mut callback = Callback {
        vtable: callable,
        row: 0x7700 as *mut c_void,
    };
    let mut on = 1_u8;
    // SAFETY: the click handler's call, on a callable of ours; the row is never read.
    unsafe { (callable.call)(&mut callback, ptr::null_mut(), &mut on) };
    assert!(ON.get());
    // SAFETY: the page's call; the row is never read.
    unsafe { refresh::<FakeFeature>(0x7700 as *mut c_void) };
    assert_eq!(
        events(),
        [
            Event::Set(true),
            Event::SetLook(0x7700, true),
            Event::Save(PathBuf::from("retrofit.ini")),
            Event::SetLook(0x7700, true),
        ]
    );
}

#[test]
fn a_function_the_sites_give_no_shape_of_or_that_does_not_fit_is_refused() {
    let at = |storage, pointer| Some(CallbackOffsets { storage, pointer });
    assert_eq!(
        shape_of_callback(at(0x58, 0x38), Some(0x98)).ok(),
        at(0x58, 0x38)
    );
    for (callback, size) in [
        (at(0x58, 0x38), Some(0x97)),
        (None, Some(0x98)),
        (at(0x58, 0x38), None),
    ] {
        assert!(
            shape_of_callback(callback, size).is_err(),
            "{callback:?} in {size:?}"
        );
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn the_on_off_rows_function_holds_our_callable_on_every_known_build() {
    for exe in stored() {
        let sites = exe.on_off_row();
        assert!(
            shape_of_callback(sites.callback_offsets(), sites.row_size()).is_ok(),
            "{}",
            exe.version
        );
    }
}
