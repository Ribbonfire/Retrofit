//! A fake main menu and fake MyGUI functions that record every call the button and the panel make.

use super::*;

/// A recorded call to a fake MyGUI function, with each widget given by its label.
#[derive(Debug, PartialEq)]
pub enum Call {
    /// A widget created: its type, skin, parent and place. Its label is its name, or its skin plus a counter.
    Make(String, String, String, [i32; 4]),
    /// The widget just created is Overlapped, on no layer of its own (baseCreateWidget).
    Overlapped(String),
    Place(String, [i32; 4]),
    Write(String, String),
    Visible(String, bool),
    Colour(String, [f32; 4]),
    Alpha(String, f32),
    /// A TextBox's text colour.
    TextColour(String, [f32; 4]),
    Texture(String, String),
    Font(String, String),
    Align(String, u32),
    /// Whether it takes keyboard or mouse input.
    Input(String, bool),
    Watch(String),
}

thread_local! {
    pub static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
    /// Every fake widget's storage, kept allocated so a later widget never reuses an earlier one's address.
    #[expect(
        clippy::vec_box,
        reason = "the button holds each widget's address, which must not move as the Vec grows"
    )]
    pub static STORAGE: RefCell<Vec<Box<[usize; 0x20]>>> = const { RefCell::new(Vec::new()) };
    pub static LABELS: RefCell<HashMap<usize, String>> = RefCell::new(HashMap::new());
    /// Each widget's children by name, for the fake findWidget.
    pub static CHILDREN: RefCell<HashMap<(usize, String), *mut c_void>> = RefCell::new(HashMap::new());
    /// When set, the vtable the fake createWidgetT gives new widgets instead of the one for their type.
    pub static MADE_VTABLE: Cell<Option<usize>> = const { Cell::new(None) };
    /// Whether the fake `clicks::watch` refuses every widget.
    pub static WATCH_REFUSES: Cell<bool> = const { Cell::new(false) };
    /// The single widget the fake `clicks::watch` refuses, by label.
    pub static WATCH_REFUSED: Cell<Option<&'static str>> = const { Cell::new(None) };
    /// Whether an update is offered for a retry, and how many times RETRY UPDATE was pressed.
    pub static OFFERED: Cell<bool> = const { Cell::new(false) };
    pub static PRESSED: Cell<usize> = const { Cell::new(0) };
    /// The fake input for the next frame.
    pub static CLICK: Cell<Option<*mut c_void>> = const { Cell::new(None) };
    pub static WHEEL: Cell<Option<(*mut c_void, i32)>> = const { Cell::new(None) };
    pub static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
    pub static ESCAPE: Cell<bool> = const { Cell::new(false) };
    /// Whether the fake Steam overlay is up.
    pub static OVERLAY: Cell<bool> = const { Cell::new(false) };
    /// How many times the fake picture folder was opened, and whether pictures are ready.
    pub static PICTURES_OPENED: Cell<usize> = const { Cell::new(0) };
    pub static PICTURES_READY: Cell<bool> = const { Cell::new(false) };
    /// The preview URLs the last picture request prefetched.
    pub static AHEAD: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// The last value passed to the fake `escape_guard::take`, and how many times the fake guard was installed.
    pub static TAKEN: Cell<Option<bool>> = const { Cell::new(None) };
    pub static GUARDS: Cell<usize> = const { Cell::new(0) };
    /// The watched widget the fake `clicks::focused` reports under the mouse.
    pub static FOCUSED: Cell<Option<*mut c_void>> = const { Cell::new(None) };
    /// How many times the fonts were reloaded.
    pub static REFRESHED: Cell<usize> = const { Cell::new(0) };
    /// The fake Workshop state and the requests it received, and whether the fake community skins are shown.
    pub static SNAPSHOT: RefCell<Snapshot> = RefCell::new(Snapshot::default());
    pub static ASKED: RefCell<Vec<Ask>> = const { RefCell::new(Vec::new()) };
    pub static SKINS_SHOWN: Cell<bool> = const { Cell::new(true) };
    /// The search text the fake getCaption returns, and the UString it returns it in.
    pub static TYPED: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
    pub static TYPED_STRING: RefCell<[usize; 4]> = const { RefCell::new([0; 4]) };
    /// The EditBoxes passed to the fake getCaption, by label.
    pub static READS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// The fake part states, and the switches the panel made.
    pub static STATUSES: RefCell<[Status; 4]> = const { RefCell::new([Status::On; 4]) };
    pub static SWITCHED: RefCell<Vec<Effect>> = const { RefCell::new(Vec::new()) };
    /// The fake EditBox vtable, with its font and alignment setters in TextBox's slots.
    pub static EDIT_VTABLE: Box<[usize; 32]> = {
        let mut slots = Box::new([0usize; 32]);
        slots[TEXTBOX_SET_FONT_SLOT as usize] = edit_set_font as *const () as usize;
        slots[TEXTBOX_SET_TEXT_ALIGN_SLOT as usize] = set_text_align as *const () as usize;
        slots
    };
}

pub fn edit_vtable() -> usize {
    EDIT_VTABLE.with(|slots| slots.as_ptr() as usize)
}

pub const WIDGET_VTABLE: usize = 0x7ff8_3000_0000;
pub const BUTTON_VTABLE: usize = 0x7ff8_3100_0000;
pub const IMAGE_BOX_VTABLE: usize = 0x7ff8_3200_0000;
pub const TEXTBOX_VTABLE: usize = 0x7ff8_3300_0000;

/// The game's button panel at 1080p, OPTIONS and EXIT GAME in it, and EXIT GAME's caption and icon.
pub const BUTTON_PANEL: [i32; 4] = [0, 489, 385, 313];
pub const OPTIONS: [i32; 4] = [73, 189, 312, 63];
pub const EXIT: [i32; 4] = [73, 250, 312, 63];
pub const EXIT_CAPTION: [i32; 4] = [73, 6, 211, 51];
pub const EXIT_ICON: [i32; 4] = [29, 15, 30, 30];
/// The panel layout at 1080p (as checked in `layout`'s tests).
pub fn panel_1080p() -> PanelPlaces {
    PanelPlaces {
        dimmer: [0, 0, 1920, 1080],
        panel: [870, 0, 1050, 1080],
        header: [0, 0, 630, 98],
        icon: [37, 34, 30, 30],
        title: [84, 0, 324, 98],
        close: [457, 28, 140, 42],
        body: layout::body::body_places(1050, 1080),
    }
}
pub const BODY: [f32; 4] = [39.0 / 255.0, 43.0 / 255.0, 47.0 / 255.0, 1.0];
pub const HEADER: [f32; 4] = [33.0 / 255.0, 36.0 / 255.0, 41.0 / 255.0, 1.0];

pub fn record(call: Call) {
    CALLS.with_borrow_mut(|calls| calls.push(call));
}

pub fn calls() -> Vec<Call> {
    CALLS.with_borrow_mut(std::mem::take)
}

pub fn s(text: &str) -> String {
    text.to_owned()
}

/// A fake widget with `vtable`, labelled `label`, at `coord`.
pub fn widget(vtable: usize, coord: [i32; 4], label: &str) -> *mut c_void {
    let widget = STORAGE.with_borrow_mut(|storage| {
        let mut widget = Box::new([0usize; 0x20]);
        widget[0] = vtable;
        let address = widget.as_mut_ptr().cast::<c_void>();
        storage.push(widget);
        address
    });
    LABELS.with_borrow_mut(|labels| labels.insert(widget as usize, label.to_owned()));
    place(widget, coord);
    widget
}

pub fn label(widget: *mut c_void) -> String {
    LABELS.with_borrow(|labels| labels.get(&(widget as usize)).cloned().unwrap_or_default())
}

pub fn place(widget: *mut c_void, coord: [i32; 4]) {
    // SAFETY: a fake widget's storage, which extends past the offset.
    unsafe {
        widget
            .byte_add(WIDGET_COORD_OFFSET)
            .cast::<[i32; 4]>()
            .write_unaligned(coord);
    }
}

pub fn coord(widget: *mut c_void) -> [i32; 4] {
    // SAFETY: as above.
    unsafe { coord_of(widget) }
}

pub fn add(parent: *mut c_void, name: &str, child: *mut c_void) {
    CHILDREN.with_borrow_mut(|children| children.insert((parent as usize, name.to_owned()), child));
}

pub fn child(parent: *mut c_void, name: &str) -> *mut c_void {
    CHILDREN.with_borrow(|children| children[&(parent as usize, name.to_owned())])
}

// The button calls each fake with the same arguments as the real function.
pub unsafe fn text_of(string: *const MsvcString) -> String {
    // SAFETY: a string the button built over text that is alive for the call.
    String::from_utf8(unsafe { (*string).bytes() }.to_vec()).expect("UTF-8")
}

pub unsafe extern "C-unwind" fn find(parent: *mut c_void, name: *const MsvcString) -> *mut c_void {
    // SAFETY: as above.
    let name = unsafe { text_of(name) };
    CHILDREN.with_borrow(|children| {
        children
            .get(&(parent as usize, name))
            .copied()
            .unwrap_or(std::ptr::null_mut())
    })
}

pub unsafe extern "C-unwind" fn create(
    parent: *mut c_void,
    kind: *const MsvcString,
    skin: *const MsvcString,
    coord: *const [i32; 4],
    align: u32,
    name: *const MsvcString,
) -> *mut c_void {
    // SAFETY: as above; the button's coordinates, alive for the call.
    let ([kind, skin, name], coord) =
        unsafe { ([text_of(kind), text_of(skin), text_of(name)], *coord) };
    assert_eq!(align, 2 | 8, "kept at its parent's top left");
    let vtable = MADE_VTABLE.get().unwrap_or(match kind.as_str() {
        "Button" => BUTTON_VTABLE,
        "ImageBox" => IMAGE_BOX_VTABLE,
        "TextBox" => TEXTBOX_VTABLE,
        "EditBox" => edit_vtable(),
        _ => WIDGET_VTABLE,
    });
    let label = if name.is_empty() {
        let count = LABELS.with_borrow(|labels| {
            labels
                .values()
                .filter(|label| label.starts_with(&skin))
                .count()
        });
        format!("{skin}{}", count + 1)
    } else {
        name.clone()
    };
    record(Call::Make(kind, skin, self::label(parent), coord));
    let made = widget(vtable, coord, &label);
    if !name.is_empty() {
        add(parent, &name, made);
    }
    made
}

/// The fake baseCreateWidget; only the style, layer and template flag differ from `create`.
pub unsafe extern "C-unwind" fn base_create(
    parent: *mut c_void,
    style: i32,
    kind: *const MsvcString,
    skin: *const MsvcString,
    coord: *const [i32; 4],
    align: u32,
    layer: *const MsvcString,
    name: *const MsvcString,
    template: bool,
) -> *mut c_void {
    // SAFETY: as above.
    let layer = unsafe { text_of(layer) };
    assert!(layer.is_empty(), "on no layer of its own, not {layer}");
    assert!(!template, "a widget of its own, not a skin's part");
    // SAFETY: as above.
    let made = unsafe { create(parent, kind, skin, coord, align, name) };
    if style == 2 {
        record(Call::Overlapped(label(made)));
    }
    made
}

pub unsafe extern "C-unwind" fn set_coord(
    widget: *mut c_void,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
) {
    place(widget, [left, top, width, height]);
    record(Call::Place(label(widget), [left, top, width, height]));
}

pub unsafe extern "C-unwind" fn caption(widget: *mut c_void, text: *const MsvcString) {
    // SAFETY: as above.
    record(Call::Write(label(widget), unsafe { text_of(text) }));
}

pub unsafe extern "C-unwind" fn set_visible(widget: *mut c_void, visible: bool) {
    record(Call::Visible(label(widget), visible));
}

pub unsafe extern "C-unwind" fn set_font(widget: *mut c_void, font: *const MsvcString) {
    // SAFETY: as above.
    record(Call::Font(label(widget), unsafe { text_of(font) }));
}

/// EditBox's own setFontName, called through its vtable.
pub unsafe extern "C-unwind" fn edit_set_font(widget: *mut c_void, font: *const MsvcString) {
    // SAFETY: as above.
    let font = unsafe { text_of(font) };
    record(Call::Font(label(widget), format!("EditBox {font}")));
}

pub unsafe extern "C-unwind" fn set_text_colour(widget: *mut c_void, colour: *const [f32; 4]) {
    // SAFETY: the colour, alive for the call.
    record(Call::TextColour(label(widget), unsafe { *colour }));
}

pub unsafe extern "C-unwind" fn set_text_align(widget: *mut c_void, align: u32) {
    record(Call::Align(label(widget), align));
}

pub unsafe extern "C-unwind" fn set_colour(widget: *mut c_void, colour: *const [f32; 4]) {
    // SAFETY: the button's colour, alive for the call.
    record(Call::Colour(label(widget), unsafe { *colour }));
}

pub unsafe extern "C-unwind" fn set_alpha(widget: *mut c_void, alpha: f32) {
    record(Call::Alpha(label(widget), alpha));
}

pub unsafe extern "C-unwind" fn set_texture(widget: *mut c_void, name: *const MsvcString) {
    // SAFETY: as above.
    record(Call::Texture(label(widget), unsafe { text_of(name) }));
}

/// Returns the search text as a UString: a pointer to its units, its length and its capacity (`mygui::ustring`).
pub unsafe extern "C-unwind" fn get_caption(edit_box: *mut c_void) -> *const u8 {
    READS.with_borrow_mut(|reads| reads.push(label(edit_box)));
    let (pointer, length) = TYPED.with_borrow(|units| (units.as_ptr() as usize, units.len()));
    TYPED_STRING.with_borrow_mut(|string| {
        *string = [pointer, 0, length, length.max(8)];
        string.as_ptr().cast()
    })
}

pub fn status_of(part: Part) -> Status {
    STATUSES.with_borrow(|statuses| {
        statuses[Part::ALL.iter().position(|&of| of == part).expect("a part")]
    })
}

pub fn set_status(part: Part, status: Status) {
    STATUSES.with_borrow_mut(|statuses| {
        statuses[Part::ALL.iter().position(|&of| of == part).expect("a part")] = status
    });
}

pub fn switch_part(part: Part, on: bool) {
    SWITCHED.with_borrow_mut(|switched| switched.push(Effect::Switch(part, on)));
    set_status(
        part,
        if on {
            Status::On
        } else {
            Status::OffAfterRestart
        },
    );
}

pub fn all_parts_on() {
    SWITCHED.with_borrow_mut(|switched| switched.push(Effect::AllOn));
    for part in Part::ALL {
        set_status(part, Status::On);
    }
}

pub unsafe extern "C-unwind" fn set_shadow(_widget: *mut c_void, _on: bool) {
    unreachable!("the button sets no shadow");
}

pub unsafe extern "C-unwind" fn focus(input: *mut c_void, on: bool) {
    // SAFETY: the WidgetInput base of a fake widget, inside its storage.
    let widget = unsafe { input.byte_sub(WIDGET_INPUT_OFFSET) };
    record(Call::Input(label(widget), on));
}

pub unsafe fn watch(widget: *mut c_void) -> Result<(), String> {
    record(Call::Watch(label(widget)));
    if WATCH_REFUSES.get()
        || WATCH_REFUSED
            .get()
            .is_some_and(|refused| refused == label(widget))
    {
        Err(
            "the button's click slot holds 0x1, which starts [cc], not WidgetInput's empty one"
                .to_owned(),
        )
    } else {
        Ok(())
    }
}

pub fn hook() -> Hook {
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
            set_colour: set_text_colour,
            set_shadow_colour: set_colour,
            set_shadow,
        },
        widget_vtable: WIDGET_VTABLE,
        button_vtable: BUTTON_VTABLE,
        image_box_vtable: IMAGE_BOX_VTABLE,
        edit_box_vtable: edit_vtable(),
        get_caption,
        set_coord,
        set_colour,
        set_alpha,
        set_image_texture: set_texture,
        base_create,
        watch,
        take_click: || CLICK.take(),
        take_wheel: || WHEEL.take(),
        take_drag: || DRAG.take(),
        escape_down: || ESCAPE.get(),
        focused: || FOCUSED.get(),
        overlay_up: || OVERLAY.get(),
        guard: fake_guard,
        take_escape: |open| TAKEN.set(Some(open)),
        fit: fake_fit,
        refresh_fonts: || REFRESHED.set(REFRESHED.get() + 1),
        open_pictures: fake_open_pictures,
        parts: Parts {
            status: status_of,
            switch: switch_part,
            all_on: all_parts_on,
            skins: || Some(2),
            skins_shown: || SKINS_SHOWN.get(),
            show_skins: |shown| SKINS_SHOWN.set(shown),
        },
        workshop: Workshop {
            snapshot: || SNAPSHOT.with_borrow(Clone::clone),
            ask: |ask| ASKED.with_borrow_mut(|asked| asked.push(ask)),
            is_skin: |_| false,
            pictures: fake_pictures,
            clock: || NOW,
        },
        retry: Retry {
            offered: || OFFERED.get(),
            press: || {
                OFFERED.set(false);
                PRESSED.set(PRESSED.get() + 1);
            },
            withdraw: || OFFERED.set(false),
        },
        state: Mutex::new(MenuState::default()),
        given_up: AtomicBool::new(false),
        guarded: AtomicBool::new(false),
    }
}

/// The fake `glyphs::fit`: text with Cyrillic needs the font "Fallback", and a small capital K becomes K.
pub fn fake_fit(text: &str, _: &CStr) -> Fitted {
    Fitted {
        text: text.contains('ᴋ').then(|| text.replace('ᴋ', "K")),
        font: text
            .contains(|ch| ('а'..='я').contains(&ch))
            .then(|| c"Fallback".to_owned()),
    }
}

/// The fake `picture_folder::open`, which only counts calls.
pub unsafe fn fake_open_pictures() {
    PICTURES_OPENED.set(PICTURES_OPENED.get() + 1);
}

/// The fake `pictures::in_sight`: once pictures are ready, each is named after its preview URL.
pub fn fake_pictures(previews: &[Option<Preview<'_>>], ahead: &[&str]) -> Vec<Option<String>> {
    AHEAD.set(ahead.iter().map(|&address| address.to_owned()).collect());
    previews
        .iter()
        .map(|preview| {
            let (address, place) = preview.filter(|_| PICTURES_READY.get())?;
            Some(format!("{address} {place:?}"))
        })
        .collect()
}

/// The fake `keep_escape`, which only counts calls.
pub unsafe fn fake_guard() {
    GUARDS.set(GUARDS.get() + 1);
}

/// A fake MainMenuRootGui with its root pointer at the offset discovery pins, plus its button panel.
pub struct FakeMenu {
    pub object: Box<[usize; 2]>,
    pub root: *mut c_void,
    pub button_panel: *mut c_void,
    pub exit: *mut c_void,
}

impl FakeMenu {
    /// A menu in the state the game's build leaves it.
    pub fn built() -> Self {
        let mut menu = Self {
            object: Box::new([0; 2]),
            root: std::ptr::null_mut(),
            button_panel: std::ptr::null_mut(),
            exit: std::ptr::null_mut(),
        };
        menu.build();
        menu
    }

    pub fn build(&mut self) {
        self.root = widget(WIDGET_VTABLE, [0, 0, 1920, 1080], "root");
        self.object[MENU_ROOT_OFFSET / 8] = self.root as usize;
        self.build_buttons();
    }

    /// A new button panel under the same root, as when a menu rebuilds only its buttons.
    pub fn build_buttons(&mut self) {
        self.button_panel = widget(WIDGET_VTABLE, BUTTON_PANEL, "ButtonPanel");
        add(self.root, "ButtonPanel", self.button_panel);
        add(
            self.button_panel,
            "Options",
            widget(BUTTON_VTABLE, OPTIONS, "Options"),
        );
        self.exit = widget(BUTTON_VTABLE, EXIT, "Exit");
        add(self.button_panel, "Exit", self.exit);
        add(
            self.exit,
            "ButtonCaption",
            widget(TEXTBOX_VTABLE, EXIT_CAPTION, "ExitCaption"),
        );
        add(
            self.exit,
            "ButtonIcon",
            widget(IMAGE_BOX_VTABLE, EXIT_ICON, "ExitIcon"),
        );
    }

    /// A frame long enough to finish any slide the previous frame started.
    pub fn step(&self, hook: &Hook) {
        self.step_for(hook, 1.0);
    }

    pub fn step_for(&self, hook: &Hook, seconds: f32) {
        // SAFETY: the fake menu's live object and widgets, on this thread.
        unsafe { hook.follow(self.object.as_ptr().cast_mut().cast(), seconds) };
    }

    pub fn steps(&self, hook: &Hook, count: usize) {
        (0..count).for_each(|_| self.step(hook));
    }

    pub fn button(&self) -> *mut c_void {
        child(self.button_panel, "Retrofit.ModsButton")
    }

    pub fn retry(&self) -> *mut c_void {
        child(self.button_panel, "Retrofit.RetryButton")
    }

    pub fn close(&self) -> *mut c_void {
        let panel = child(self.root, "Retrofit.ModsPanel");
        LABELS.with_borrow(|labels| {
            labels
                .iter()
                .find(|(_, label)| label.as_str() == "SecondaryButton1")
                .map(|(&widget, _)| widget as *mut c_void)
                .filter(|_| !panel.is_null())
                .expect("CLOSE made")
        })
    }
}

pub fn fresh() {
    calls();
    LABELS.with_borrow_mut(HashMap::clear);
    MADE_VTABLE.set(None);
    WATCH_REFUSES.set(false);
    WATCH_REFUSED.set(None);
    OFFERED.set(false);
    PRESSED.set(0);
    CLICK.set(None);
    WHEEL.set(None);
    ESCAPE.set(false);
    OVERLAY.set(false);
    PICTURES_OPENED.set(0);
    PICTURES_READY.set(false);
    TAKEN.set(None);
    GUARDS.set(0);
    FOCUSED.set(None);
    REFRESHED.set(0);
    SNAPSHOT.set(Snapshot::default());
    ASKED.with_borrow_mut(Vec::clear);
    SKINS_SHOWN.set(true);
    TYPED.with_borrow_mut(Vec::clear);
    STATUSES.set([Status::On; 4]);
    SWITCHED.with_borrow_mut(Vec::clear);
    READS.with_borrow_mut(Vec::clear);
}

/// The text written by the calls in `made`.
pub fn written(made: &[Call]) -> Vec<String> {
    made.iter()
        .filter_map(|call| match call {
            Call::Write(_, text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// A menu with the panel open, and the hook that opened it.
pub fn opened() -> (Hook, FakeMenu) {
    let (hook, menu) = with_button();
    CLICK.set(Some(menu.button()));
    menu.steps(&hook, 2);
    calls();
    (hook, menu)
}

/// The body button that takes `target`'s clicks, visible or hidden as `shown` says.
pub fn button_for(hook: &Hook, target: Target, shown: bool) -> *mut c_void {
    let state = hook.state.lock().expect("the state");
    let panel = state.panel.as_ref().expect("the panel");
    (0..panel.specs.len())
        .find(|&index| {
            panel.specs[index].takes == Takes::Click(target) && panel.looks[index].visible == shown
        })
        .map(|index| panel.widgets.body[index])
        .expect("the button")
}

pub fn switched() -> Vec<Effect> {
    SWITCHED.with_borrow_mut(std::mem::take)
}

pub fn reads() -> Vec<String> {
    READS.with_borrow_mut(std::mem::take)
}

/// A menu with the MODS button created, and the hook that created it.
pub fn with_button() -> (Hook, FakeMenu) {
    fresh();
    let hook = hook();
    let menu = FakeMenu::built();
    menu.step(&hook);
    calls();
    (hook, menu)
}
