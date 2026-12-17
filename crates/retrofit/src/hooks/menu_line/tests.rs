use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use super::*;
use crate::hooks::msvc::MsvcString;
use crate::speed_up::state::Reason;

/// Calls to the fake MyGUI functions, in order.
#[derive(Debug, PartialEq)]
enum Call {
    Make([i32; 4]),
    Place([i32; 4]),
    Write(String),
    Visible(bool),
}

/// Style and input settings applied to a created line, in order.
#[derive(Debug, PartialEq)]
enum Look {
    Font(String),
    Align(u32),
    Colour([f32; 4]),
    ShadowColour([f32; 4]),
    Shadow(bool),
    /// Keyboard focus first, then mouse focus.
    Input(bool),
}

thread_local! {
    static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
    /// Storage of every fake widget, kept allocated so no later widget reuses an earlier one's address.
    #[expect(
        clippy::vec_box,
        reason = "the line holds each widget's address, which must not move as the Vec grows"
    )]
    static STORAGE: RefCell<Vec<Box<[usize; 0x20]>>> = const { RefCell::new(Vec::new()) };
    /// Each widget's children by name, for the fake findWidget.
    static CHILDREN: RefCell<HashMap<(usize, String), *mut c_void>> = RefCell::new(HashMap::new());
    /// The vtable the fake createWidgetT gives new widgets.
    static MADE_VTABLE: Cell<usize> = const { Cell::new(TEXTBOX_VTABLE) };
    /// Added to the top coordinate the fake createWidgetT stores, as if the IntCoord sat at another offset.
    static MADE_SHIFT: Cell<i32> = const { Cell::new(0) };
    /// The value the fake `speed_up::state::now` returns.
    static SPEED_UP: Cell<Option<State>> = const { Cell::new(Some(State::On)) };
    static LOOKS: RefCell<Vec<Look>> = const { RefCell::new(Vec::new()) };
}

const TEXTBOX_VTABLE: usize = 0x7ff8_1000_0000;
const WIDGET_VTABLE: usize = 0x7ff8_3000_0000;
/// The game's version line in the footer at 1080p: as wide as the panel, its top a quarter of the panel's height above
/// the panel's bottom.
const VERSION_1080P: [i32; 4] = [0, 99, 919, 19];
/// One line height above it.
const OVER_1080P: [i32; 4] = [0, 80, 919, 19];

fn record(call: Call) {
    CALLS.with_borrow_mut(|calls| calls.push(call));
}

fn calls() -> Vec<Call> {
    CALLS.with_borrow_mut(std::mem::take)
}

fn looks() -> Vec<Look> {
    LOOKS.with_borrow_mut(std::mem::take)
}

fn line_text(said: Option<&str>) -> String {
    let version = env!("CARGO_PKG_VERSION");
    match said {
        Some(said) => format!("Retrofit {version}. {said}"),
        None => format!("Retrofit {version}"),
    }
}

fn works() -> String {
    line_text(Some("Physics speed-up: works"))
}

/// A fake widget with `vtable`, placed at `coord`.
fn widget(vtable: usize, coord: [i32; 4]) -> *mut c_void {
    let widget = STORAGE.with_borrow_mut(|storage| {
        let mut widget = Box::new([0usize; 0x20]);
        widget[0] = vtable;
        let address = widget.as_mut_ptr().cast::<c_void>();
        storage.push(widget);
        address
    });
    place(widget, coord);
    widget
}

/// Writes `coord` where MyGUI keeps a widget's IntCoord.
fn place(widget: *mut c_void, coord: [i32; 4]) {
    // SAFETY: a fake widget's storage is large enough to hold the IntCoord at this offset.
    unsafe {
        widget
            .byte_add(WIDGET_COORD_OFFSET)
            .cast::<[i32; 4]>()
            .write_unaligned(coord);
    }
}

fn add(parent: *mut c_void, name: &CStr, child: *mut c_void) {
    let name = name.to_str().expect("ASCII").to_owned();
    CHILDREN.with_borrow_mut(|children| children.insert((parent as usize, name), child));
}

// The fakes below receive the same arguments from the line as the real functions do.
unsafe fn text_of(string: *const MsvcString) -> String {
    // SAFETY: the line passes a string over text that outlives the call.
    String::from_utf8(unsafe { (*string).bytes() }.to_vec()).expect("UTF-8")
}

unsafe extern "C-unwind" fn find(parent: *mut c_void, name: *const MsvcString) -> *mut c_void {
    // SAFETY: as above.
    let name = unsafe { text_of(name) };
    CHILDREN.with_borrow(|children| {
        children
            .get(&(parent as usize, name))
            .copied()
            .unwrap_or(std::ptr::null_mut())
    })
}

unsafe extern "C-unwind" fn create(
    parent: *mut c_void,
    kind: *const MsvcString,
    skin: *const MsvcString,
    coord: *const [i32; 4],
    align: u32,
    name: *const MsvcString,
) -> *mut c_void {
    // SAFETY: as above; the coordinates also outlive the call.
    let ([kind, skin, name], coord) =
        unsafe { ([text_of(kind), text_of(skin), text_of(name)], *coord) };
    assert_eq!(
        [kind.as_str(), skin.as_str(), name.as_str()],
        ["TextBox", "TextBox", NAME.to_str().expect("ASCII")]
    );
    assert_eq!(align, 2 | 8, "kept at the panel's top left");
    record(Call::Make(coord));
    let [left, top, width, height] = coord;
    let made = widget(
        MADE_VTABLE.get(),
        [left, top + MADE_SHIFT.get(), width, height],
    );
    add(parent, NAME, made);
    made
}

unsafe extern "C-unwind" fn set_coord(
    widget: *mut c_void,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
) {
    place(widget, [left, top, width, height]);
    record(Call::Place([left, top, width, height]));
}

unsafe extern "C-unwind" fn caption(_widget: *mut c_void, text: *const MsvcString) {
    // SAFETY: as above.
    record(Call::Write(unsafe { text_of(text) }));
}

unsafe extern "C-unwind" fn set_visible(_widget: *mut c_void, visible: bool) {
    record(Call::Visible(visible));
}

fn look(look: Look) {
    LOOKS.with_borrow_mut(|looks| looks.push(look));
}

unsafe extern "C-unwind" fn set_font(_widget: *mut c_void, font: *const MsvcString) {
    // SAFETY: as above.
    look(Look::Font(unsafe { text_of(font) }));
}

unsafe extern "C-unwind" fn set_text_align(_widget: *mut c_void, align: u32) {
    look(Look::Align(align));
}

unsafe extern "C-unwind" fn set_colour(_widget: *mut c_void, colour: *const [f32; 4]) {
    // SAFETY: the line's colour outlives the call.
    look(Look::Colour(unsafe { *colour }));
}

unsafe extern "C-unwind" fn set_shadow_colour(_widget: *mut c_void, colour: *const [f32; 4]) {
    // SAFETY: as above.
    look(Look::ShadowColour(unsafe { *colour }));
}

unsafe extern "C-unwind" fn set_shadow(_widget: *mut c_void, on: bool) {
    look(Look::Shadow(on));
}

unsafe extern "C-unwind" fn focus(_input: *mut c_void, on: bool) {
    look(Look::Input(on));
}

fn hook() -> Hook {
    Hook {
        mygui: MyGuiCalls {
            find,
            create,
            need_key_focus: focus,
            need_mouse_focus: focus,
            caption,
            textbox_vtable: TEXTBOX_VTABLE,
            set_visible,
            set_font,
            set_text_align,
            set_colour,
            set_shadow_colour,
            set_shadow,
        },
        widget_vtable: WIDGET_VTABLE,
        set_coord,
        speed_up: || SPEED_UP.get(),
        language: || Some("English".to_owned()),
        test: None,
        state: Mutex::new(LineState::default()),
        given_up: AtomicBool::new(false),
    }
}

/// A stand-in MainMenuRootGui, holding its root pointer at the offset discovery verifies, and its footer.
struct FakeMenu {
    object: Box<[usize; 2]>,
    root: *mut c_void,
    panel: *mut c_void,
    version: *mut c_void,
}

impl FakeMenu {
    /// A menu as the game builds it: the root, its BottomPanel and the Version line inside the panel.
    fn built() -> Self {
        let mut menu = Self {
            object: Box::new([0; 2]),
            root: std::ptr::null_mut(),
            panel: std::ptr::null_mut(),
            version: std::ptr::null_mut(),
        };
        menu.build();
        menu
    }

    fn build(&mut self) {
        self.root = widget(WIDGET_VTABLE, [0, 0, 1920, 1080]);
        self.object[MENU_ROOT_OFFSET / 8] = self.root as usize;
        self.panel = widget(WIDGET_VTABLE, [499, 948, 919, 132]);
        add(self.root, PANEL_NAME, self.panel);
        self.version = widget(TEXTBOX_VTABLE, VERSION_1080P);
        add(self.panel, VERSION_NAME, self.version);
    }

    fn step(&self, hook: &Hook) {
        // SAFETY: the fake menu's live object and widgets, on this thread.
        unsafe { hook.follow(self.object.as_ptr().cast_mut().cast()) };
    }

    fn steps(&self, hook: &Hook, count: usize) {
        (0..count).for_each(|_| self.step(hook));
    }
}

fn fresh() {
    calls();
    looks();
    MADE_VTABLE.set(TEXTBOX_VTABLE);
    MADE_SHIFT.set(0);
    SPEED_UP.set(Some(State::On));
}

#[test]
fn the_line_is_made_over_the_games_version_line_as_wide_in_its_look_with_its_text() {
    fresh();
    let hook = hook();
    let menu = FakeMenu::built();
    let ((), lines) = log::capture::lines(|| menu.step(&hook));
    assert_eq!(calls(), [Call::Make(OVER_1080P), Call::Write(works())]);
    // The version line's style (SM_TextTiny, centred, white, faint shadow), and no input.
    assert_eq!(
        looks(),
        [
            Look::Font("SM_TextTiny".to_owned()),
            Look::Align(0),
            Look::Colour([1.0, 1.0, 1.0, 1.0]),
            Look::ShadowColour([0.0, 0.0, 0.0, 0.2]),
            Look::Shadow(true),
            Look::Input(false),
            Look::Input(false),
        ]
    );
    assert_eq!(lines, ["main menu line: made over the game's version line"]);
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 5));
    assert_eq!(calls(), [], "nothing changed");
    assert!(lines.is_empty(), "{lines:?}");
}

#[test]
fn the_line_follows_the_version_line_as_the_view_resizes_and_says_when_the_speed_up_turns_off_and_on()
 {
    fresh();
    let hook = hook();
    let menu = FakeMenu::built();
    menu.step(&hook);
    calls();
    place(menu.version, [0, 140, 1280, 26]);
    menu.steps(&hook, 3);
    assert_eq!(calls(), [Call::Place([0, 114, 1280, 26])], "moved once");
    SPEED_UP.set(Some(State::Partial(Reason::Cpu)));
    menu.steps(&hook, 3);
    assert_eq!(
        calls(),
        [Call::Write(line_text(Some(
            "Physics speed-up: #fec72eworks in part (no AVX2/FMA3)"
        )))],
        "written once"
    );
    SPEED_UP.set(Some(State::Off));
    menu.step(&hook);
    assert_eq!(
        calls(),
        [Call::Write(line_text(None))],
        "nothing said while off"
    );
    SPEED_UP.set(Some(State::On));
    menu.step(&hook);
    assert_eq!(calls(), [Call::Write(works())]);
}

#[test]
fn the_text_is_in_the_language_the_game_shows() {
    fresh();
    let mut hook = hook();
    hook.language = || Some("Russian".to_owned());
    SPEED_UP.set(Some(State::Partial(Reason::Cpu)));
    FakeMenu::built().step(&hook);
    assert_eq!(
        calls(),
        [
            Call::Make(OVER_1080P),
            Call::Write(line_text(Some(
                "Ускорение физики: #fec72eработает частично (нет AVX2/FMA3)"
            )))
        ]
    );
}

#[test]
fn a_rebuilt_menu_gets_a_new_line_and_a_line_found_but_not_kept_is_set_whole() {
    fresh();
    let hook = hook();
    let mut menu = FakeMenu::built();
    menu.step(&hook);
    calls();
    menu.build();
    menu.step(&hook);
    assert_eq!(calls(), [Call::Make(OVER_1080P), Call::Write(works())]);
    // A second hook's state has never seen this line.
    let other = self::hook();
    menu.step(&other);
    assert_eq!(calls(), [Call::Place(OVER_1080P), Call::Write(works())]);
    // Nor has the first hook seen the line the second creates in the next menu, at the same place and text.
    menu.build();
    menu.step(&other);
    calls();
    menu.step(&hook);
    assert_eq!(calls(), [Call::Place(OVER_1080P), Call::Write(works())]);
}

#[test]
fn no_menu_yet_touches_nothing_and_a_footer_not_there_yet_waits_said_once() {
    fresh();
    let hook = hook();
    let mut menu = FakeMenu::built();
    let built = menu.object[MENU_ROOT_OFFSET / 8];
    menu.object[MENU_ROOT_OFFSET / 8] = 0;
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 3));
    assert_eq!(calls(), []);
    assert!(lines.is_empty(), "{lines:?}");

    let empty_root = widget(WIDGET_VTABLE, [0, 0, 1920, 1080]);
    menu.object[MENU_ROOT_OFFSET / 8] = empty_root as usize;
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 3));
    assert_eq!(calls(), []);
    assert_eq!(
        lines,
        ["main menu line: waits, the menu has no BottomPanel"]
    );
    let empty_panel = widget(WIDGET_VTABLE, [499, 948, 919, 132]);
    add(empty_root, PANEL_NAME, empty_panel);
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 3));
    assert_eq!(calls(), []);
    assert!(lines.is_empty(), "said once a run: {lines:?}");

    menu.object[MENU_ROOT_OFFSET / 8] = built;
    menu.step(&hook);
    assert_eq!(calls(), [Call::Make(OVER_1080P), Call::Write(works())]);
}

#[test]
fn a_version_line_with_no_room_over_it_waits_said_once() {
    fresh();
    let hook = hook();
    let menu = FakeMenu::built();
    place(menu.version, [0, 10, 919, 19]);
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 3));
    assert_eq!(calls(), []);
    assert_eq!(
        lines,
        [
            "main menu line: waits, the game's version line is at 0, 10, 919 x 19, with no room over it"
        ]
    );
    place(menu.version, VERSION_1080P);
    menu.step(&hook);
    assert_eq!(calls(), [Call::Make(OVER_1080P), Call::Write(works())]);
}

#[test]
fn a_place_read_back_elsewhere_hides_the_line_and_turns_it_off_for_the_run() {
    fresh();
    let hook = hook();
    let menu = FakeMenu::built();
    MADE_SHIFT.set(4);
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 3));
    assert_eq!(calls(), [Call::Make(OVER_1080P), Call::Visible(false)]);
    assert_eq!(
        lines,
        [
            "main menu line: off for this run, the line's place reads back as [0, 84, 919, 19], not the [0, 80, \
             919, 19] it was made at"
        ]
    );
}

#[test]
fn a_widget_of_another_class_turns_the_line_off_for_the_run_and_says_why() {
    // The expected log text, how the case breaks a built menu, and whether the line still asks MyGUI to create one.
    type Case = (&'static str, fn(&mut FakeMenu), bool);
    let cases: [Case; 5] = [
        (
            "the widget named MainMenu has the vtable 0x7ff83000000",
            |menu| {
                // SAFETY: the fake root's storage.
                unsafe { menu.root.cast::<usize>().write(WIDGET_VTABLE >> 4) };
            },
            false,
        ),
        (
            "the widget named BottomPanel has the vtable 0x7ff81000000",
            |menu| {
                // SAFETY: the fake panel's storage.
                unsafe { menu.panel.cast::<usize>().write(TEXTBOX_VTABLE >> 4) };
            },
            false,
        ),
        (
            "the widget named Version has the vtable 0x7ff830000000, not TextBox's",
            |menu| {
                // SAFETY: the fake version line's storage.
                unsafe { menu.version.cast::<usize>().write(WIDGET_VTABLE) };
            },
            false,
        ),
        (
            "the widget named Retrofit.MainMenuLine has the vtable 0x7ff830000000, not TextBox's",
            |menu| add(menu.panel, NAME, widget(WIDGET_VTABLE, OVER_1080P)),
            false,
        ),
        (
            "MyGUI made a widget with the vtable 0x7ff830000000, not TextBox's",
            |_| {
                MADE_VTABLE.set(WIDGET_VTABLE);
            },
            true,
        ),
    ];
    for (why, break_it, makes) in cases {
        fresh();
        let hook = hook();
        let mut menu = FakeMenu::built();
        break_it(&mut menu);
        let ((), lines) = log::capture::lines(|| menu.steps(&hook, 3));
        assert!(
            matches!(&lines[..], [line] if line.starts_with("main menu line: off for this run, ")
                && line.contains(why)),
            "{why}: {lines:?}"
        );
        let made: &[Call] = if makes {
            &[Call::Make(OVER_1080P)]
        } else {
            &[]
        };
        assert_eq!(calls(), made, "{why}: nothing written, once off");
        assert_eq!(looks(), [], "{why}: no look set");
    }
}

#[test]
fn a_panic_of_ours_turns_the_line_off_for_the_run() {
    fresh();
    let mut hook = hook();
    hook.language = || panic!("a test's panic in the text");
    let menu = FakeMenu::built();
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 3));
    assert_eq!(calls(), [], "nothing made");
    assert_eq!(lines, ["main menu line: off for this run, it panicked"]);
}

#[test]
fn the_line_goes_one_height_over_a_plausible_version_line_only() {
    assert_eq!(place_over(VERSION_1080P), Some(OVER_1080P));
    assert_eq!(
        place_over([-12, 19, 919, 19]),
        Some([-12, 0, 919, 19]),
        "the panel's top"
    );
    for odd in [
        [0, 18, 919, 19],
        [0, 99, 919, 0],
        [0, 99, 0, 19],
        [0, 99, 919, MAX_LINE_HEIGHT + 1],
        [0, 99, MAX_SIDE + 1, 19],
        [MAX_SIDE + 1, 99, 919, 19],
        [0, MAX_SIDE + 1, 919, 19],
        [i32::MIN, i32::MIN, i32::MIN, i32::MIN],
    ] {
        assert_eq!(place_over(odd), None, "{odd:?}");
    }
}
