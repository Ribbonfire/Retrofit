use std::cell::{Cell, RefCell};

use super::*;
use crate::hooks::option_rows::test_page::{
    self, CONTROL, PageCall, Record, SLOT, SLOT_STACK_OFFSET, fake_page, no_slot, page_memory,
};

// What the fake game functions and the fake mode saw, per test thread.
#[derive(Debug, PartialEq, Eq)]
enum Event {
    Page(PageCall),
    Construct {
        slot: usize,
        label: Vec<u8>,
        key: Vec<u8>,
        empty_function: bool,
    },
    AddItem {
        caption: Vec<u8>,
        value: Option<i32>,
    },
    Select(Vec<u8>),
    Set(Readout),
    Save(PathBuf),
}

thread_local! {
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static MODE_NOW: Cell<Readout> = const { Cell::new(Readout::Off) };
    static GERMAN: Cell<bool> = const { Cell::new(false) };
    // The maker under test, which the fake dropdown calls back from inside addItem and select as the game's does.
    static UNDER_TEST: Cell<*const RowMaker> = const { Cell::new(ptr::null()) };
    static ALLOCS_LEFT: Cell<usize> = const { Cell::new(usize::MAX) };
    // Problems a fake found in its arguments. A panic inside a "C" fake would abort the whole test binary, so the
    // fakes record them here and `events` fails the test.
    static WRONG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn record(event: Event) {
    EVENTS.with_borrow_mut(|events| events.push(event));
}

fn wrong(what: String) {
    WRONG.with_borrow_mut(|wrong| wrong.push(what));
}

fn events() -> Vec<Event> {
    assert_eq!(WRONG.take(), Vec::<String>::new(), "what the fakes saw");
    EVENTS.take()
}

struct Seen;

impl Record for Seen {
    fn page(call: PageCall) {
        record(Event::Page(call));
    }
}

const GAME_VTABLE: usize = 0x14d_9768;
const HOLDER_VTABLE: usize = 0x14c_a000;
/// What a fake addItem leaves in the holder it frees, as the game's does; a holder read after that is not an item.
const FREED: usize = 0xfeee_feee_feee_feee;

static ENGLISH: Captions = Captions {
    label: c"Performance Readout (Retrofit)",
    items: [c"#{MENU_OPTION_OFF}", c"Simple", c"Detailed"],
};
static GERMAN_TEXTS: Captions = Captions {
    label: c"Leistungsanzeige (Retrofit)",
    items: [c"#{MENU_OPTION_OFF}", c"Einfach", c"Detailliert"],
};

fn fake_captions() -> &'static Captions {
    if GERMAN.get() {
        &GERMAN_TEXTS
    } else {
        &ENGLISH
    }
}

// The game's allocator, handing out memory while ALLOCS_LEFT lasts.
unsafe extern "C" fn fake_alloc(size: usize) -> *mut c_void {
    let left = ALLOCS_LEFT.get();
    if left == 0 {
        // SAFETY: a fake that only notes the call.
        return unsafe { test_page::no_memory::<Seen>(size) };
    }
    ALLOCS_LEFT.set(left - 1);
    // SAFETY: a fake that only allocates.
    unsafe { test_page::alloc::<Seen>(size) }
}

// The constructor, as far as the row is concerned: it copies the strings and the function, sets the class's vptr, and
// leaves an empty function in the row.
unsafe extern "C" fn fake_construct(
    row: *mut c_void,
    slot: *mut c_void,
    label: *const MsvcString,
    key: *const MsvcString,
    function: *const EmptyFunction,
) -> *mut c_void {
    // SAFETY: the arguments `add` passes, alive for the call; an EmptyFunction is 8 words, its impl the last.
    let (label, key, empty_function) = unsafe {
        let words = function.cast::<[usize; 8]>().read();
        (
            (*label).bytes().to_vec(),
            (*key).bytes().to_vec(),
            words == [0; 8],
        )
    };
    record(Event::Construct {
        slot: slot as usize,
        label,
        key,
        empty_function,
    });
    // SAFETY: memory of the row's size from `fake_alloc`.
    unsafe {
        row.cast::<usize>().write(GAME_VTABLE);
        row.byte_add(0xa0).cast::<usize>().write(0);
    }
    row
}

// The value an Any holds, if its content is a Holder of ours.
fn value_of(value: &Any) -> Option<i32> {
    // SAFETY: the holders `add` makes, from `fake_alloc`.
    unsafe {
        (!value.content.is_null() && value.content.cast::<usize>().read() == HOLDER_VTABLE).then(
            || {
                value
                    .content
                    .byte_add(HOLDER_VALUE_OFFSET)
                    .cast::<i32>()
                    .read()
            },
        )
    }
}

// The dropdown calls the row's function by itself on every addItem and select, more often than the game's, which
// clicks item 0 only for a caption it does not show. First with an Any with no content, then with an item's value.
fn dropdown_calls_back(item_0: *mut c_void) {
    let maker = UNDER_TEST.get();
    if maker.is_null() {
        return;
    }
    for content in [ptr::null_mut(), item_0] {
        let value = Any { content };
        // SAFETY: the maker under test, alive while its add or show runs.
        unsafe { (*maker).choose(&value) };
    }
}

unsafe extern "C" fn fake_add_item(
    row: *mut c_void,
    caption: *const MsvcString,
    value: *mut Any,
    additional: *const MsvcString,
    font: *const MsvcString,
) {
    // SAFETY: the arguments `add` passes, alive for the call.
    let (caption, value, extra) = unsafe {
        (
            (*caption).bytes().to_vec(),
            &*value,
            [(*additional).bytes().len(), (*font).bytes().len()],
        )
    };
    if extra != [0, 0] {
        wrong(format!(
            "additional text and font of {extra:?} bytes, not none"
        ));
    }
    // SAFETY: the row `add` made, of 0xa8 bytes.
    if unsafe { row.cast::<usize>().read() } != maker_vtable() {
        wrong("an item added to a row that is not ours yet".to_owned());
    }
    record(Event::AddItem {
        caption,
        value: value_of(value),
    });
    dropdown_calls_back(value.content);
    // addItem keeps a clone and frees the holder it was given.
    if !value.content.is_null() {
        // SAFETY: a holder `add` made, of 0x10 bytes.
        unsafe { value.content.cast::<usize>().write(FREED) };
    }
}

unsafe extern "C" fn fake_select(_row: *mut c_void, caption: *const MsvcString) {
    // SAFETY: the caption `show` passes.
    record(Event::Select(unsafe { (*caption).bytes().to_vec() }));
    dropdown_calls_back(holder_any(HOLDER_VTABLE, 0).content);
}

fn fake_get() -> Readout {
    MODE_NOW.get()
}

fn fake_set(mode: Readout) {
    record(Event::Set(mode));
    MODE_NOW.set(mode);
}

fn fake_save(ini: &Path) {
    record(Event::Save(ini.to_path_buf()));
}

fn page_of_few_allocations() -> Page {
    Page {
        alloc: fake_alloc,
        ..fake_page::<Seen>()
    }
}

thread_local! {
    static VTABLE: &'static RowVtable = Box::leak(Box::new(RowVtable {
        locator: 0x10c,
        slots: [0x3f29e0, refresh as *const () as usize],
    }));
}

fn maker_vtable() -> usize {
    VTABLE.with(|vtable| vtable.slots.as_ptr() as usize)
}

fn fake_maker_of_rows() -> RowMaker {
    RowMaker {
        construct: fake_construct,
        maker: test_page::maker::<Seen>,
        add_item: fake_add_item,
        select: fake_select,
        vtable: VTABLE.with(|vtable| *vtable),
        type_info: 0,
        holder_vtable: HOLDER_VTABLE,
        captions: fake_captions,
        mode: Mode {
            get: fake_get,
            set: fake_set,
            save: fake_save,
        },
        ini: PathBuf::from("retrofit.ini"),
        added: AtomicBool::new(false),
        built: Mutex::new(None),
        inside: AtomicBool::new(false),
    }
}

// Runs `f` with `maker` as the one the fake dropdown calls back.
fn under_test<R>(maker: &RowMaker, f: impl FnOnce() -> R) -> R {
    UNDER_TEST.set(maker);
    let result = f();
    UNDER_TEST.set(ptr::null());
    result
}

fn add_item(caption: &str, value: i32) -> Event {
    Event::AddItem {
        caption: caption.as_bytes().to_vec(),
        value: Some(value),
    }
}

#[test]
fn a_row_is_made_handed_to_the_page_then_filled_as_the_page_fills_physics_quality() {
    MODE_NOW.set(Readout::Simple);
    let maker = fake_maker_of_rows();
    let (memory, rows) = page_memory();
    // SAFETY: fakes of the game's functions over a stand-in page.
    let label = under_test(&maker, || unsafe {
        maker.add(&page_of_few_allocations(), rows)
    })
    .expect("added");
    let events = events();
    let Some(Event::Page(PageCall::Maker(row))) = events.get(6) else {
        panic!("the shared pointer is made right after the constructor: {events:?}");
    };
    let row = *row;
    assert_eq!(
        events,
        [
            Event::Page(PageCall::Alloc(0x10)),
            Event::Page(PageCall::Alloc(0x10)),
            Event::Page(PageCall::Alloc(0x10)),
            Event::Page(PageCall::StackAdd(
                memory.as_ptr() as usize + SLOT_STACK_OFFSET
            )),
            Event::Page(PageCall::Alloc(0xa8)),
            Event::Construct {
                slot: SLOT,
                label: b"Performance Readout (Retrofit)".to_vec(),
                key: b"RetrofitPerformanceReadout".to_vec(),
                empty_function: true,
            },
            Event::Page(PageCall::Maker(row)),
            Event::Page(PageCall::Push(row)),
            Event::Page(PageCall::Release(CONTROL)),
            add_item("#{MENU_OPTION_OFF}", 0),
            add_item("Simple", 1),
            add_item("Detailed", 2),
        ],
        "the dropdown's own calls from inside addItem set nothing"
    );
    assert_eq!(label, c"Performance Readout (Retrofit)");
    // SAFETY: the row `fake_alloc` made, of 0xa8 bytes.
    let word = |offset: usize| unsafe { (row as *const u8).add(offset).cast::<usize>().read() };
    assert_eq!(word(0), maker_vtable(), "our vtable");
    assert_eq!(
        word(0x68),
        ptr::from_ref(&CALLBACK_VTABLE) as usize,
        "our callable"
    );
    assert_eq!(word(0x70), row, "which knows its row");
    assert_eq!(word(0xa0), row + 0x68, "kept in the function's own storage");
    assert!(!maker.inside.load(Ordering::Relaxed));
}

#[test]
fn a_page_with_no_slot_to_give_gets_no_row() {
    let page = Page {
        stack_add: no_slot::<Seen>,
        ..page_of_few_allocations()
    };
    let (_memory, rows) = page_memory();
    // SAFETY: as above.
    let added = unsafe { fake_maker_of_rows().add(&page, rows) };
    assert_eq!(added, Err("the page's stack gave no slot"));
    assert!(
        matches!(
            events()[..],
            [
                Event::Page(PageCall::Alloc(0x10)),
                Event::Page(PageCall::Alloc(0x10)),
                Event::Page(PageCall::Alloc(0x10)),
                Event::Page(PageCall::StackAdd(_))
            ]
        ),
        "no row allocated"
    );
}

#[test]
fn an_allocator_with_no_memory_for_a_holder_takes_no_slot() {
    ALLOCS_LEFT.set(2);
    let (_memory, rows) = page_memory();
    // SAFETY: as above.
    let added = unsafe { fake_maker_of_rows().add(&page_of_few_allocations(), rows) };
    ALLOCS_LEFT.set(usize::MAX);
    assert_eq!(added, Err("the game's allocator gave no memory"));
    assert_eq!(
        events(),
        [
            Event::Page(PageCall::Alloc(0x10)),
            Event::Page(PageCall::Alloc(0x10)),
            Event::Page(PageCall::Alloc(0x10))
        ],
        "the page was not asked for a slot"
    );
}

#[test]
fn an_allocator_with_no_memory_for_the_row_gets_no_constructor_call() {
    ALLOCS_LEFT.set(3);
    let (_memory, rows) = page_memory();
    // SAFETY: as above.
    let added = unsafe { fake_maker_of_rows().add(&page_of_few_allocations(), rows) };
    ALLOCS_LEFT.set(usize::MAX);
    assert_eq!(added, Err("the game's allocator gave no memory"));
    assert!(
        matches!(
            events()[3..],
            [
                Event::Page(PageCall::StackAdd(_)),
                Event::Page(PageCall::Alloc(0xa8))
            ]
        ),
        "nothing constructed or pushed"
    );
}

#[test]
fn the_first_row_is_said_once_and_a_row_left_out_says_why_each_time() {
    let maker = fake_maker_of_rows();
    let (_memory, rows) = page_memory();
    let first_line =
        "performance readout: the row \"Performance Readout (Retrofit)\" stands on the Display page".to_owned();
    for expected in [vec![first_line], Vec::new()] {
        // SAFETY: as above.
        let ((), lines) =
            log::capture::lines(|| unsafe { maker.add_logged(&page_of_few_allocations(), rows) });
        assert!(
            matches!(events().last(), Some(Event::AddItem { .. })),
            "a row each time"
        );
        assert_eq!(lines, expected);
    }
    let empty = Page {
        stack_add: no_slot::<Seen>,
        ..page_of_few_allocations()
    };
    // SAFETY: as above.
    let ((), lines) = log::capture::lines(|| unsafe { maker.add_logged(&empty, rows) });
    assert_eq!(
        lines,
        [
            "performance readout: no row on the Display page this time, the page's stack gave no slot"
        ]
    );
    assert!(
        matches!(events().last(), Some(Event::Page(PageCall::StackAdd(_)))),
        "nothing past the slot"
    );
}

#[test]
fn a_refresh_selects_the_mode_with_the_texts_the_row_was_built_with() {
    let maker = fake_maker_of_rows();
    let row = 0x7700 as *mut c_void;
    // SAFETY: fakes; the row is never read.
    unsafe { maker.show(row) };
    assert_eq!(events(), [], "no row built, nothing to select");
    GERMAN.set(true);
    let (_memory, rows) = page_memory();
    // SAFETY: as above.
    unsafe { maker.add(&page_of_few_allocations(), rows) }.expect("added");
    GERMAN.set(false);
    events();
    for (mode, caption) in [
        (Readout::Off, "#{MENU_OPTION_OFF}"),
        (Readout::Simple, "Einfach"),
        (Readout::Detailed, "Detailliert"),
    ] {
        MODE_NOW.set(mode);
        // SAFETY: as above.
        under_test(&maker, || unsafe { maker.show(row) });
        assert_eq!(
            events(),
            [Event::Select(caption.as_bytes().to_vec())],
            "the dropdown's own call from inside select sets nothing"
        );
    }
    assert!(!maker.inside.load(Ordering::Relaxed));
}

// An Any whose content is a Holder of ours with `value`, leaked for the test.
fn holder_any(vtable: usize, value: i32) -> Any {
    let words = Box::leak(Box::new([vtable, value as u32 as usize]));
    Any {
        content: words.as_mut_ptr().cast(),
    }
}

#[test]
fn a_click_sets_and_saves_a_new_mode_and_the_shown_one_saves_nothing() {
    let maker = fake_maker_of_rows();
    MODE_NOW.set(Readout::Off);
    // SAFETY: a live Any.
    unsafe { maker.choose(&holder_any(HOLDER_VTABLE, 2)) };
    assert_eq!(
        events(),
        [
            Event::Set(Readout::Detailed),
            Event::Save(PathBuf::from("retrofit.ini"))
        ]
    );
    // SAFETY: as above.
    unsafe { maker.choose(&holder_any(HOLDER_VTABLE, 2)) };
    assert_eq!(events(), []);
    // SAFETY: as above.
    unsafe { maker.choose(&holder_any(HOLDER_VTABLE, 1)) };
    assert_eq!(
        events(),
        [
            Event::Set(Readout::Simple),
            Event::Save(PathBuf::from("retrofit.ini"))
        ]
    );
}

#[test]
fn a_value_that_is_no_item_of_ours_is_no_click() {
    let maker = fake_maker_of_rows();
    MODE_NOW.set(Readout::Simple);
    let empty = Any {
        content: ptr::null_mut(),
    };
    for value in [
        empty,
        holder_any(0x13c_cf00, 0),
        holder_any(HOLDER_VTABLE, 3),
        holder_any(HOLDER_VTABLE, -1),
    ] {
        // SAFETY: a live Any.
        unsafe { maker.choose(&value) };
    }
    assert_eq!(events(), []);
}

#[test]
fn inside_is_what_it_was_after_a_nested_call_or_a_caught_panic() {
    let maker = fake_maker_of_rows();
    let is_inside = || maker.inside.load(Ordering::Relaxed);
    maker.inside(|| {
        maker.inside(|| {});
        assert!(is_inside(), "the outer call is still inside");
    });
    assert!(!is_inside());
    let unwound = panic::catch_unwind(AssertUnwindSafe(|| {
        maker.inside(|| panic!("a bug inside addItem's loop"));
    }));
    assert!(unwound.is_err());
    assert!(!is_inside(), "clicks count again after a caught panic");
}

#[test]
fn every_mode_has_its_item_and_each_item_its_mode() {
    for (index, mode) in ITEMS.into_iter().enumerate() {
        assert_eq!(item_of(mode), index);
    }
}
