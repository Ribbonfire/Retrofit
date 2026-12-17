use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use super::meter::SPAN_WINDOWS;
use super::strips::{self, Coord};
use super::widget::{NAME, StripCalls};
use super::*;
use crate::game::build::{
    GUI_WORLDS_OFFSET, PHYSICS_LEVEL_OFFSET, WORLD_LIST_OFFSET, WORLD_NODE_WORLD_OFFSET,
    WORLD_PHYSICS_OFFSET,
};
use crate::hooks::msvc::MsvcString;
use crate::hooks::mygui::FlagFn;

/// What the fake MyGUI functions were called for, in order.
#[derive(Debug, PartialEq)]
enum Call {
    Find,
    Make,
    Visible(bool),
    Write(String),
    /// The strips' backing made, with every bar, dot and line in it.
    MakeStrips,
    StripsVisible(bool),
    /// The strips drawn: the backing's place, then each widget's look in it.
    DrawStrips,
}

thread_local! {
    static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
    /// The HUD's current root, the only parent the fake createWidgetT accepts.
    static ROOT: Cell<usize> = const { Cell::new(0) };
    /// The box once made, with the root it was made under; the fake findWidget finds it only under that root.
    static WIDGET: Cell<Option<(usize, *mut c_void)>> = const { Cell::new(None) };
    /// The vtable the fake createWidgetT gives everything it makes.
    static MADE_VTABLE: Cell<usize> = const { Cell::new(TEXTBOX_VTABLE) };
    /// The fake widget's storage: a vtable, then the rest of a MyGUI widget, its WidgetInput at +0x70.
    static WIDGET_STORAGE: RefCell<Box<[usize; 0x20]>> = RefCell::new(Box::new([0; 0x20]));
    /// Calls that set the box's look or input since the last check.
    static SETTINGS: Cell<u32> = const { Cell::new(0) };
    /// What the fake `speed_up::state::now` returns.
    static SPEED_UP: Cell<Option<State>> = const { Cell::new(None) };
    /// What the fake `language::saved` returns, and how many times it was called.
    static LANGUAGE: Cell<Option<&'static str>> = const { Cell::new(None) };
    static LANGUAGE_READS: Cell<u32> = const { Cell::new(0) };
    /// The storage of every strip widget made, kept allocated so no later widget reuses an earlier one's address.
    #[expect(
        clippy::vec_box,
        reason = "the readout holds each widget's address, which must not move as the Vec grows"
    )]
    static STRIP_STORAGE: RefCell<Vec<Box<[usize; 0x20]>>> = const { RefCell::new(Vec::new()) };
    /// The last backing made, with the root it was made under, and the widgets made in it, in order.
    static BACKING: Cell<Option<(usize, *mut c_void)>> = const { Cell::new(None) };
    static IN_BACKING: RefCell<Vec<*mut c_void>> = const { RefCell::new(Vec::new()) };
    /// Whether the fake findWidget finds the backing under its root.
    static BACKING_FOUND: Cell<bool> = const { Cell::new(true) };
    /// The vtables the fake createWidgetT gives the backing and the widgets in it.
    static MADE_BACKING_VTABLE: Cell<usize> = const { Cell::new(WIDGET_VTABLE) };
    static MADE_STRIP_VTABLE: Cell<usize> = const { Cell::new(WIDGET_VTABLE) };
    /// The size the fake getTextSize gives the box's text.
    static TEXT_SIZE: Cell<[i32; 2]> = const { Cell::new(TEXT_1080P) };
    /// Each strip widget's place, colour and alpha as last set, by its address.
    static PAINTED: RefCell<HashMap<usize, Painted>> = RefCell::new(HashMap::new());
    /// Focus flags turned off on strip widgets.
    static STRIP_INPUTS_OFF: Cell<u32> = const { Cell::new(0) };
}

const TEXTBOX_VTABLE: usize = 0x7ff8_1000_0000;
const HUD_VTABLE: usize = 0x7ff8_2000_0000;
const WIDGET_VTABLE: usize = 0x7ff8_3000_0000;
/// The size the fake getTextSize gives whatever the box holds: three lines' height at 1080p.
const TEXT_1080P: [i32; 2] = [180, 78];
/// The backing's name under the root and the skins of the strips, as the game's layouts name theirs.
const STRIPS_NAME: &str = "Retrofit.PerformanceReadout.Strips";
const BACKING_SKIN: &str = "HudBackgroundLarge";
const PLAIN_SKIN: &str = "WhiteSkin";
/// A bar and a dot for each window of the strips' span, and three lines.
const IN_EACH_BACKING: usize = 2 * SPAN_WINDOWS + 3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Painted {
    coord: Coord,
    colour: [f32; 4],
    alpha: f32,
}

fn record(call: Call) {
    CALLS.with_borrow_mut(|calls| calls.push(call));
}

fn calls() -> Vec<Call> {
    CALLS.with_borrow_mut(std::mem::take)
}

// The box that every call on it must receive.
fn the_box() -> *mut c_void {
    WIDGET.get().expect("the box was made").1
}

// Each fake is called by the readout with the arguments its real function takes.
unsafe fn text_of(string: *const MsvcString) -> String {
    // SAFETY: a string the readout made over text alive for the call.
    String::from_utf8(unsafe { (*string).bytes() }.to_vec()).expect("UTF-8")
}

// The widget made under `root` in `made`, or null.
fn under(made: Option<(usize, *mut c_void)>, root: *mut c_void) -> *mut c_void {
    made.filter(|&(parent, _)| parent == root as usize)
        .map_or(std::ptr::null_mut(), |(_, widget)| widget)
}

unsafe extern "C-unwind" fn find(root: *mut c_void, name: *const MsvcString) -> *mut c_void {
    // SAFETY: as above.
    let name = unsafe { text_of(name) };
    // The readout checks that the strips still exist as it draws them; that is not recorded as a call of its own.
    if name == STRIPS_NAME {
        return if BACKING_FOUND.get() {
            under(BACKING.get(), root)
        } else {
            std::ptr::null_mut()
        };
    }
    assert_eq!(name, NAME.to_str().expect("ASCII"));
    record(Call::Find);
    under(WIDGET.get(), root)
}

unsafe extern "C-unwind" fn create(
    parent: *mut c_void,
    kind: *const MsvcString,
    skin: *const MsvcString,
    _coord: *const [i32; 4],
    _align: u32,
    name: *const MsvcString,
) -> *mut c_void {
    // SAFETY: as above.
    let [kind, skin, name] = unsafe { [text_of(kind), text_of(skin), text_of(name)] };
    if kind == "Widget" {
        return make_strip_widget(parent, &skin, &name);
    }
    assert_eq!(
        parent as usize,
        ROOT.get(),
        "made under the HUD's current root"
    );
    assert_eq!(
        [kind.as_str(), skin.as_str(), name.as_str()],
        ["TextBox", "TextBox", NAME.to_str().expect("ASCII")]
    );
    record(Call::Make);
    let widget = WIDGET_STORAGE.with_borrow_mut(|storage| {
        storage[0] = MADE_VTABLE.get();
        storage.as_mut_ptr().cast::<c_void>()
    });
    WIDGET.set(Some((parent as usize, widget)));
    widget
}

// A strip widget: the backing under the root, before the box there, or a plain one in the backing.
fn make_strip_widget(parent: *mut c_void, skin: &str, name: &str) -> *mut c_void {
    let is_backing = name == STRIPS_NAME;
    let widget = STRIP_STORAGE.with_borrow_mut(|storage| {
        let mut widget = Box::new([0usize; 0x20]);
        widget[0] = if is_backing {
            MADE_BACKING_VTABLE.get()
        } else {
            MADE_STRIP_VTABLE.get()
        };
        let address = widget.as_mut_ptr().cast::<c_void>();
        storage.push(widget);
        address
    });
    if is_backing {
        assert_eq!(
            parent as usize,
            ROOT.get(),
            "made under the HUD's current root"
        );
        assert!(
            under(WIDGET.get(), parent).is_null(),
            "made before the box, so the box's text draws over it"
        );
        assert_eq!(skin, BACKING_SKIN);
        record(Call::MakeStrips);
        BACKING.set(Some((parent as usize, widget)));
        IN_BACKING.with_borrow_mut(Vec::clear);
    } else {
        assert_eq!(parent, the_backing(), "made in the backing");
        assert_eq!([skin, name], [PLAIN_SKIN, ""]);
        IN_BACKING.with_borrow_mut(|widgets| widgets.push(widget));
    }
    widget
}

fn the_backing() -> *mut c_void {
    BACKING.get().expect("the backing was made").1
}

fn in_backing(widget: *mut c_void) -> bool {
    IN_BACKING.with_borrow(|widgets| widgets.contains(&widget))
}

unsafe extern "C-unwind" fn caption(widget: *mut c_void, text: *const MsvcString) {
    assert_eq!(widget, the_box());
    // SAFETY: as above.
    record(Call::Write(unsafe { text_of(text) }));
}

unsafe extern "C-unwind" fn set_visible(widget: *mut c_void, visible: bool) {
    if BACKING.get().is_some_and(|(_, backing)| backing == widget) {
        return record(Call::StripsVisible(visible));
    }
    assert_eq!(widget, the_box());
    record(Call::Visible(visible));
}

unsafe extern "C-unwind" fn set_coord(
    widget: *mut c_void,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
) {
    if widget == the_backing() {
        record(Call::DrawStrips);
    } else {
        assert!(in_backing(widget), "a widget of the backing's");
    }
    paint(widget, |painted| painted.coord = [left, top, width, height]);
}

unsafe extern "C-unwind" fn set_strip_colour(widget: *mut c_void, colour: *const [f32; 4]) {
    assert!(in_backing(widget), "a widget of the backing's");
    // SAFETY: the readout's colour, alive for the call.
    let colour = unsafe { *colour };
    paint(widget, |painted| painted.colour = colour);
}

unsafe extern "C-unwind" fn set_alpha(widget: *mut c_void, alpha: f32) {
    assert!(in_backing(widget), "a widget of the backing's");
    paint(widget, |painted| painted.alpha = alpha);
}

fn paint(widget: *mut c_void, change: impl FnOnce(&mut Painted)) {
    PAINTED.with_borrow_mut(|painted| change(painted.entry(widget as usize).or_default()));
}

unsafe extern "C-unwind" fn text_size(text_box: *mut c_void, size: *mut [i32; 2]) -> *mut [i32; 2] {
    assert_eq!(text_box, the_box());
    // SAFETY: the readout's size, alive for the call.
    unsafe { size.write(TEXT_SIZE.get()) };
    size
}

// Setting the box's look and input is only counted: the values are the game's look, which was checked on screen.
fn settings() -> u32 {
    SETTINGS.replace(0)
}

fn style(widget: *mut c_void) {
    assert_eq!(widget, the_box());
    SETTINGS.set(SETTINGS.get() + 1);
}

unsafe extern "C-unwind" fn focus(input: *mut c_void, on: bool) {
    // The focus setters take the widget's WidgetInput base and turn focus off.
    assert!(!on);
    let widget = input.wrapping_byte_sub(0x70);
    if widget == the_box_if_made() {
        style(widget);
    } else {
        assert!(
            widget == the_backing() || in_backing(widget),
            "a strip widget"
        );
        STRIP_INPUTS_OFF.set(STRIP_INPUTS_OFF.get() + 1);
    }
}

fn the_box_if_made() -> *mut c_void {
    WIDGET
        .get()
        .map_or(std::ptr::null_mut(), |(_, widget)| widget)
}

unsafe extern "C-unwind" fn style_text(widget: *mut c_void, _text: *const MsvcString) {
    style(widget);
}

unsafe extern "C-unwind" fn style_align(widget: *mut c_void, _align: u32) {
    style(widget);
}

unsafe extern "C-unwind" fn style_colour(widget: *mut c_void, _colour: *const [f32; 4]) {
    style(widget);
}

unsafe extern "C-unwind" fn style_flag(widget: *mut c_void, _on: bool) {
    style(widget);
}

unsafe extern "C-unwind" fn game_step(_play_state: *mut c_void, _dt: f32) {}

/// A stand-in PlayState, its GUI, the GUI's manager, the manager's HudGui2 and the HUD's root, linked at the offsets
/// the game uses, and the game's tick counters. Every object is 8-aligned, as the game's are.
struct FakeWorld {
    play_state: Box<[usize; PLAY_STATE_GUI_OFFSET / 8 + 1]>,
    gui: Box<[usize; 0x1f8 / 8]>,
    _manager: Box<[usize; 5]>,
    hud: Box<[usize; 0x78 / 8]>,
    /// Every root the HUD has had, the current one last. Old roots stay allocated so a new root never reuses an old
    /// one's address.
    #[expect(
        clippy::vec_box,
        reason = "the HUD holds each root's address, which must not move as the Vec grows"
    )]
    roots: Vec<Box<[usize; 4]>>,
    counters: Box<[u32; 6]>,
    /// The objects of the GUI's world list (`set_worlds`), kept allocated while the GUI points at them.
    worlds: Vec<Box<[usize]>>,
}

/// A node of the GUI's world list, as `set_worlds` makes it.
#[derive(Clone, Copy)]
enum FakeNode {
    /// A world whose physics runs at this level.
    World(u32),
    /// A world without its physics yet.
    NoPhysics,
    /// A node without its world yet.
    NoWorld,
}

impl FakeWorld {
    fn new() -> Self {
        let mut hud = Box::new([0usize; 0x78 / 8]);
        hud[0] = HUD_VTABLE;
        let mut manager = Box::new([0usize; 5]);
        manager[MANAGER_HUD_OFFSET / 8] = hud.as_ptr() as usize;
        let mut gui = Box::new([0usize; 0x1f8 / 8]);
        gui[GUI_MANAGER_OFFSET / 8] = manager.as_ptr() as usize;
        let mut play_state = Box::new([0usize; PLAY_STATE_GUI_OFFSET / 8 + 1]);
        play_state[PLAY_STATE_GUI_OFFSET / 8] = gui.as_ptr() as usize;
        let mut world = Self {
            play_state,
            gui,
            _manager: manager,
            hud,
            roots: Vec::new(),
            counters: Box::new([0; 6]),
            worlds: Vec::new(),
        };
        world.add_root();
        world
    }

    /// The GUI's worlds, in the game's list reached through the object at `GUI_WORLDS_OFFSET`: a sentinel node whose
    /// next is the first node, each node's next the one after it, the last's the sentinel. Returns the first node's
    /// address.
    fn set_worlds(&mut self, nodes: &[FakeNode]) -> usize {
        let object = |words: usize| vec![0usize; words].into_boxed_slice();
        let mut sentinel = object(2);
        let mut next = sentinel.as_ptr() as usize;
        for &node in nodes.iter().rev() {
            let mut at = object(WORLD_NODE_WORLD_OFFSET / 8 + 1);
            at[0] = next;
            if !matches!(node, FakeNode::NoWorld) {
                let mut world = object(WORLD_PHYSICS_OFFSET / 8 + 1);
                if let FakeNode::World(level) = node {
                    let mut physics = object(PHYSICS_LEVEL_OFFSET / 8 + 1);
                    // The level's u32 is the low half of its qword: x64 is little-endian.
                    physics[PHYSICS_LEVEL_OFFSET / 8] = level as usize;
                    world[WORLD_PHYSICS_OFFSET / 8] = physics.as_ptr() as usize;
                    self.worlds.push(physics);
                }
                at[WORLD_NODE_WORLD_OFFSET / 8] = world.as_ptr() as usize;
                self.worlds.push(world);
            }
            next = at.as_ptr() as usize;
            self.worlds.push(at);
        }
        sentinel[0] = next;
        let mut owner = object(WORLD_LIST_OFFSET / 8 + 1);
        owner[WORLD_LIST_OFFSET / 8] = sentinel.as_ptr() as usize;
        self.gui[GUI_WORLDS_OFFSET / 8] = owner.as_ptr() as usize;
        self.worlds.push(sentinel);
        self.worlds.push(owner);
        next
    }

    // Makes the node at `address` its own next, so the list never returns to its sentinel.
    fn loop_node(&mut self, address: usize) {
        let node = self
            .worlds
            .iter_mut()
            .find(|object| object.as_ptr() as usize == address)
            .expect("a node of the list");
        node[0] = address;
    }

    fn levels(&self) -> Levels {
        // SAFETY: the stand-in GUI, its worlds linked as the game's, on this thread.
        unsafe { levels::running(self.gui.as_ptr().cast()) }
    }

    // A new root under the HUD, without the box.
    fn add_root(&mut self) {
        let root = Box::new([0usize; 4]);
        self.hud[HUD_ROOT_OFFSET / 8] = root.as_ptr() as usize;
        ROOT.set(root.as_ptr() as usize);
        self.roots.push(root);
    }

    fn play_state(&mut self) -> *mut c_void {
        self.play_state.as_mut_ptr().cast()
    }

    fn hook(&self) -> Hook {
        let focus: FlagFn = focus;
        Hook {
            step: game_step,
            hud_vtable: HUD_VTABLE,
            tick_counters: self.counters.as_ptr() as usize,
            mygui: MyGuiCalls {
                find,
                create,
                need_key_focus: focus,
                need_mouse_focus: focus,
                caption,
                textbox_vtable: TEXTBOX_VTABLE,
                set_visible,
                set_font: style_text,
                set_text_align: style_align,
                set_colour: style_colour,
                set_shadow_colour: style_colour,
                set_shadow: style_flag,
            },
            strips: None,
            reads_level: true,
            speed_up: || SPEED_UP.get(),
            language: || {
                LANGUAGE_READS.set(LANGUAGE_READS.get() + 1);
                LANGUAGE.get().map(str::to_owned)
            },
            state: Mutex::new(ReadoutState::default()),
            given_up: AtomicBool::new(false),
        }
    }

    // The hook as installed when discovery also found the strip functions.
    fn hook_with_strips(&self) -> Hook {
        let mut hook = self.hook();
        hook.strips = Some(StripCalls {
            widget_vtable: WIDGET_VTABLE,
            set_colour: set_strip_colour,
            set_alpha,
            set_coord,
            text_size,
        });
        hook
    }

    fn set_tick(&mut self, tick: u32) {
        // The tick is [0] - [2] + [5] + 1.
        self.counters[0] = tick.wrapping_sub(1);
    }

    fn hide_hud(&mut self, hidden: bool) {
        let hud = self.hud.as_mut_ptr().cast::<u8>();
        // SAFETY: a byte inside the HUD's 0x78.
        unsafe { hud.add(HUD_HIDDEN_OFFSET).write(u8::from(hidden)) };
    }

    fn set_hud_vtable(&mut self, vtable: usize) {
        self.hud[0] = vtable;
    }

    // The world's HUD is rebuilt; the box stays under the old root.
    fn rebuild_hud(&mut self) {
        self.add_root();
    }
}

/// Steps at 50 frames a second while the game ticks 40 times a second.
struct Clock {
    start: Instant,
    frame: u32,
}

const FRAME: Duration = Duration::from_millis(20);
// One window is 25 frames at 50 a second: a reading is due at every 25th frame, the first frame only starting the
// count. Any 25 consecutive frames contain one.
const WINDOW_FRAMES: u32 = 25;

impl Clock {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            frame: 0,
        }
    }

    // `frames` steps of the hook, each at the next frame's time and tick.
    fn run(&mut self, hook: &Hook, world: &mut FakeWorld, mode: Readout, frames: u32) {
        for _ in 0..frames {
            let now = self.start + FRAME * self.frame;
            world.set_tick(self.frame * 4 / 5);
            // SAFETY: a stand-in PlayState linked as the game's, on this thread, as the game's main thread.
            unsafe { hook.after_step(world.play_state(), mode, now) };
            self.frame += 1;
        }
    }
}

fn fresh() {
    calls();
    settings();
    WIDGET.set(None);
    MADE_VTABLE.set(TEXTBOX_VTABLE);
    SPEED_UP.set(None);
    LANGUAGE.set(None);
    LANGUAGE_READS.set(0);
    STRIP_STORAGE.with_borrow_mut(Vec::clear);
    BACKING.set(None);
    IN_BACKING.with_borrow_mut(Vec::clear);
    BACKING_FOUND.set(true);
    MADE_BACKING_VTABLE.set(WIDGET_VTABLE);
    MADE_STRIP_VTABLE.set(WIDGET_VTABLE);
    TEXT_SIZE.set(TEXT_1080P);
    PAINTED.with_borrow_mut(HashMap::clear);
    STRIP_INPUTS_OFF.set(0);
}

fn first_line() -> [Call; 3] {
    [
        Call::Find,
        Call::Make,
        Call::Write("50 FPS   40 TPS".into()),
    ]
}

#[test]
fn off_counts_finds_and_makes_nothing() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook();
    Clock::new().run(&hook, &mut world, Readout::Off, 200);
    assert_eq!(calls(), []);
}

#[test]
fn simple_makes_the_box_with_its_first_line_and_writes_one_line_a_window() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook();
    let mut clock = Clock::new();
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES);
    assert_eq!(calls(), [], "nothing before the first window ends");
    let ((), lines) = log::capture::lines(|| {
        clock.run(&hook, &mut world, Readout::Simple, 1);
    });
    assert_eq!(calls(), first_line());
    assert_eq!(lines, ["performance readout: made in the world's HUD"]);
    assert_eq!(
        settings(),
        7,
        "font, alignment, colour, shadow colour, shadow and both focus flags"
    );
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES - 1);
    assert_eq!(calls(), []);
    clock.run(&hook, &mut world, Readout::Simple, 1);
    assert_eq!(calls(), [Call::Find, Call::Write("50 FPS   40 TPS".into())]);
    assert_eq!(settings(), 0, "a found box keeps its look");
}

#[test]
fn detailed_adds_the_frame_times_and_the_1_percent_low_and_says_the_speed_up_unless_the_mods_card_has_it_out()
 {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook();
    let mut clock = Clock::new();
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES + 1);
    assert_eq!(
        calls(),
        [
            Call::Find,
            Call::Make,
            Call::Write("50 FPS   40 TPS\n20.0 ms (20.0-20.0)   1% low 50 FPS".into())
        ]
    );
    assert_eq!(
        LANGUAGE_READS.get(),
        0,
        "no language read while nothing is said of the speed-up"
    );
    SPEED_UP.set(Some(State::On));
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES);
    assert_eq!(
        calls(),
        [
            Call::Find,
            Call::Write(
                "50 FPS   40 TPS\n20.0 ms (20.0-20.0)   1% low 50 FPS\nPhysics speed-up: #{ON}#ffffff".into()
            )
        ]
    );
    SPEED_UP.set(Some(State::Off));
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES);
    assert_eq!(
        calls(),
        [
            Call::Find,
            Call::Write(
                "50 FPS   40 TPS\n20.0 ms (20.0-20.0)   1% low 50 FPS\nPhysics speed-up: #fec72e#{OFF}#ffffff"
                    .into()
            )
        ]
    );
}

#[test]
fn the_speed_up_off_is_said_in_the_language_read_when_the_box_shows() {
    fresh();
    SPEED_UP.set(Some(State::Off));
    LANGUAGE.set(Some("German"));
    let mut world = FakeWorld::new();
    let hook = world.hook();
    let mut clock = Clock::new();
    let german = "50 FPS   40 TPS\n20.0 ms (20.0-20.0)   1% low 50 FPS\nPhysikbeschleunigung: #fec72e#{OFF}#ffffff";
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES + 1);
    assert_eq!(calls()[2], Call::Write(german.into()));
    assert_eq!(LANGUAGE_READS.get(), 1);
    // The options page opens over a hidden HUD; a shown box keeps its text.
    LANGUAGE.set(Some("Russian"));
    clock.run(&hook, &mut world, Readout::Detailed, 2 * WINDOW_FRAMES);
    assert_eq!(
        calls(),
        [
            Call::Find,
            Call::Write(german.into()),
            Call::Find,
            Call::Write(german.into())
        ]
    );
    assert_eq!(LANGUAGE_READS.get(), 1, "read once while the box shows");
    world.hide_hud(true);
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES);
    world.hide_hud(false);
    calls();
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES);
    assert_eq!(
        calls(),
        [
            Call::Find,
            Call::Write(
                "50 FPS   40 TPS\n20.0 ms (20.0-20.0)   1% low 50 FPS\nУскорение физики: #fec72e#{OFF}#ffffff"
                    .into()
            ),
            Call::Visible(true)
        ]
    );
    assert_eq!(LANGUAGE_READS.get(), 2, "read again as the box shows again");
    LANGUAGE.set(None);
    world.rebuild_hud();
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES);
    assert_eq!(
        calls()[2],
        Call::Write(
            "50 FPS   40 TPS\n20.0 ms (20.0-20.0)   1% low 50 FPS\nPhysics speed-up: #fec72e#{OFF}#ffffff"
                .into()
        ),
        "a new box reads it too, English without a saved language"
    );
    assert_eq!(LANGUAGE_READS.get(), 3);
}

#[test]
fn detailed_says_the_physics_level_of_each_world_in_the_games_words_once_discovery_pinned_it() {
    fresh();
    let mut world = FakeWorld::new();
    world.set_worlds(&[FakeNode::World(9), FakeNode::World(8)]);
    let hook = world.hook();
    let mut clock = Clock::new();
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES + 1);
    let levels = "#{MENU_OPTIONS_GAMEPLAY_PHYSICS_QUALITY}: #{MENU_OPTIONS_GAMEPLAY_PHYSICS_ADVANCED} / \
                  #{MENU_OPTIONS_GAMEPLAY_PHYSICS_SMART}";
    assert_eq!(
        calls()[2],
        Call::Write(format!(
            "50 FPS   40 TPS\n20.0 ms (20.0-20.0)   1% low 50 FPS\n{levels}"
        ))
    );
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES);
    assert_eq!(
        calls(),
        [Call::Find, Call::Write("50 FPS   40 TPS".into())],
        "Simple reads no level"
    );

    fresh();
    let unpinned = Hook {
        reads_level: false,
        ..world.hook()
    };
    Clock::new().run(&unpinned, &mut world, Readout::Detailed, WINDOW_FRAMES + 1);
    assert_eq!(
        calls()[2],
        Call::Write("50 FPS   40 TPS\n20.0 ms (20.0-20.0)   1% low 50 FPS".into()),
        "without the pinned offsets the level is not read"
    );
}

#[test]
fn every_level_is_said_by_the_games_tag_and_no_level_reads_the_language() {
    fresh();
    LANGUAGE.set(Some("Russian"));
    let mut world = FakeWorld::new();
    world.set_worlds(&[
        FakeNode::World(11),
        FakeNode::World(9),
        FakeNode::World(10),
        FakeNode::World(8),
    ]);
    let hook = world.hook();
    Clock::new().run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES + 1);
    assert_eq!(
        calls()[2],
        Call::Write(
            "50 FPS   40 TPS\n20.0 ms (20.0-20.0)   1% low 50 FPS\n\
             #{MENU_OPTIONS_GAMEPLAY_PHYSICS_QUALITY}: #{MENU_OPTIONS_GAMEPLAY_PHYSICS_ADVANCED} / \
             #{MENU_OPTIONS_GAMEPLAY_PHYSICS_SMART} / #{MENU_OPTIONS_GAMEPLAY_PHYSICS_SMART_FAST} / \
             #{MENU_OPTIONS_GAMEPLAY_PHYSICS_ADVANCED_FAST}"
                .into()
        )
    );
    assert_eq!(LANGUAGE_READS.get(), 0, "no word in the language to say");
}

#[test]
fn the_level_walk_takes_each_world_with_its_physics_and_stops_at_the_sentinel_or_after_64_nodes() {
    let mut world = FakeWorld::new();
    assert_eq!(world.levels(), Levels::default(), "no worlds yet");
    world.set_worlds(&[]);
    assert_eq!(world.levels(), Levels::default(), "an empty list");
    world.set_worlds(&[
        FakeNode::NoWorld,
        FakeNode::World(2),
        FakeNode::NoPhysics,
        FakeNode::World(12),
        FakeNode::World(0),
        FakeNode::World(99),
        FakeNode::World(2),
    ]);
    assert_eq!(
        world.levels().each().collect::<Vec<_>>(),
        [0, 2],
        "a node without its world, a world without its physics and a number that is no level add nothing"
    );
    let first = world.set_worlds(&[FakeNode::World(7), FakeNode::World(9)]);
    world.loop_node(first);
    assert_eq!(
        world.levels().each().collect::<Vec<_>>(),
        [7],
        "a list that never comes back ends the walk"
    );
    let mut deep = vec![FakeNode::NoWorld; 63];
    deep.push(FakeNode::World(5));
    world.set_worlds(&deep);
    assert_eq!(
        world.levels().each().collect::<Vec<_>>(),
        [5],
        "the 64th node is read"
    );
    deep.insert(0, FakeNode::NoWorld);
    world.set_worlds(&deep);
    assert_eq!(world.levels(), Levels::default(), "the 65th is not");
}

#[test]
fn the_box_hides_with_the_hud_once_and_shows_again_only_with_its_next_line() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook();
    let mut clock = Clock::new();
    clock.run(&hook, &mut world, Readout::Simple, 2 * WINDOW_FRAMES);
    calls();
    // Hidden in the frame the next reading is due: the box is hidden, not written.
    world.hide_hud(true);
    clock.run(&hook, &mut world, Readout::Simple, 1);
    assert_eq!(calls(), [Call::Find, Call::Visible(false)]);
    // Readings fall due while hidden, but nothing is written.
    clock.run(&hook, &mut world, Readout::Simple, 2 * WINDOW_FRAMES);
    assert_eq!(calls(), []);
    world.hide_hud(false);
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES - 1);
    assert_eq!(calls(), [], "its old line is never shown");
    clock.run(&hook, &mut world, Readout::Simple, 1);
    assert_eq!(
        calls(),
        [
            Call::Find,
            Call::Write("50 FPS   40 TPS".into()),
            Call::Visible(true)
        ]
    );
}

#[test]
fn turned_off_the_box_hides_once_and_then_nothing_runs() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook();
    let mut clock = Clock::new();
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES + 1);
    calls();
    clock.run(&hook, &mut world, Readout::Off, 100);
    assert_eq!(calls(), [Call::Find, Call::Visible(false)]);
    // Back on: the count restarts, and the hidden box shows with the first line without being made twice.
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES);
    assert_eq!(calls(), []);
    clock.run(&hook, &mut world, Readout::Simple, 1);
    assert_eq!(
        calls(),
        [
            Call::Find,
            Call::Write("50 FPS   40 TPS".into()),
            Call::Visible(true)
        ]
    );
}

#[test]
fn a_rebuilt_hud_gets_a_new_box_with_its_first_line() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook();
    let mut clock = Clock::new();
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES + 1);
    calls();
    world.rebuild_hud();
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES);
    assert_eq!(calls(), first_line());
}

#[test]
fn a_box_gone_with_its_hud_is_not_hidden_and_the_next_line_makes_one() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook();
    let mut clock = Clock::new();
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES + 1);
    calls();
    world.rebuild_hud();
    world.hide_hud(true);
    clock.run(&hook, &mut world, Readout::Simple, 1);
    assert_eq!(calls(), [Call::Find], "no box under the new root to hide");
    clock.run(&hook, &mut world, Readout::Simple, 2 * WINDOW_FRAMES);
    assert_eq!(calls(), [], "no box known: nothing to hide or find");
    world.hide_hud(false);
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES);
    assert_eq!(calls(), first_line());
}

#[test]
fn the_first_line_waits_while_the_hud_hides() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook();
    let mut clock = Clock::new();
    world.hide_hud(true);
    clock.run(&hook, &mut world, Readout::Simple, 3 * WINDOW_FRAMES);
    assert_eq!(calls(), [], "no box made while the HUD hides");
    world.hide_hud(false);
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES);
    assert_eq!(calls(), first_line());
}

#[test]
fn no_hud_yet_touches_nothing_and_restarts_the_count() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook();
    let mut clock = Clock::new();
    clock.run(&hook, &mut world, Readout::Simple, 5);
    // The HUD is gone for 200 ms, less than the gap that restarts the count by itself.
    let manager = world.gui[GUI_MANAGER_OFFSET / 8];
    world.gui[GUI_MANAGER_OFFSET / 8] = 0;
    clock.run(&hook, &mut world, Readout::Simple, 10);
    assert_eq!(calls(), []);
    world.gui[GUI_MANAGER_OFFSET / 8] = manager;
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES);
    assert_eq!(calls(), [], "the count starts again when the HUD is back");
    clock.run(&hook, &mut world, Readout::Simple, 1);
    assert_eq!(calls(), first_line());
}

#[test]
fn a_hud_of_another_class_skips_its_world_said_once_a_run() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook();
    let mut clock = Clock::new();
    world.set_hud_vtable(0x1234);
    let ((), lines) = log::capture::lines(|| {
        clock.run(&hook, &mut world, Readout::Simple, 3 * WINDOW_FRAMES);
    });
    assert_eq!(calls(), []);
    assert_eq!(
        lines,
        [
            "performance readout: none in this world, the world's HUD has the vtable 0x1234, not HudGui2's"
        ]
    );
    // The next world has a HudGui2 again, and the count starts with it.
    world.set_hud_vtable(HUD_VTABLE);
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES + 1);
    assert_eq!(calls(), first_line());
    world.set_hud_vtable(0x1234);
    let ((), lines) = log::capture::lines(|| {
        clock.run(&hook, &mut world, Readout::Simple, 2 * WINDOW_FRAMES);
    });
    assert_eq!(calls(), []);
    assert_eq!(lines, Vec::<String>::new(), "said once a run");
}

#[test]
fn a_box_of_another_class_turns_the_readout_off_for_the_run_and_says_why() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook();
    MADE_VTABLE.set(0x5678);
    let ((), lines) = log::capture::lines(|| {
        Clock::new().run(&hook, &mut world, Readout::Simple, 3 * WINDOW_FRAMES);
    });
    assert_eq!(
        calls(),
        [Call::Find, Call::Make],
        "nothing after the refusal"
    );
    assert_eq!(
        lines,
        [
            "performance readout: off for this run, MyGUI made a widget with the vtable 0x5678, not TextBox's"
        ]
    );

    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook();
    let mut clock = Clock::new();
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES + 1);
    calls();
    // Another widget under the root took the box's name.
    WIDGET_STORAGE.with_borrow_mut(|storage| storage[0] = 0x5678);
    let ((), lines) = log::capture::lines(|| {
        clock.run(&hook, &mut world, Readout::Simple, 3 * WINDOW_FRAMES);
    });
    assert_eq!(calls(), [Call::Find], "nothing after the refusal");
    assert_eq!(
        lines,
        [
            "performance readout: off for this run, the widget named Retrofit.PerformanceReadout has the vtable \
             0x5678, not TextBox's"
        ]
    );
}

// The strips.

// Detailed's two lines at 50 frames and 40 ticks a second, with no level read and no speed-up line.
fn detailed_line() -> Call {
    Call::Write("50 FPS   40 TPS\n20.0 ms (20.0-20.0)   1% low 50 FPS".into())
}

// The strips as last drawn match the layout of the meter's readings below box text of `lines` lines.
fn assert_drawn_from_the_meter(hook: &Hook, line_count: usize) {
    let layout = {
        let state = hook.state.lock().expect("no panic held the lock");
        strips::layout(TEXT_SIZE.get(), line_count, state.meter.recent())
            .expect("text with a height")
    };
    let widgets = IN_BACKING.with_borrow(Vec::clone);
    assert_eq!(widgets.len(), IN_EACH_BACKING);
    let looks = layout
        .bars
        .iter()
        .chain(&layout.dots)
        .chain(&layout.hairlines);
    PAINTED.with_borrow(|painted| {
        assert_eq!(painted[&(the_backing() as usize)].coord, layout.backing);
        for (widget, look) in widgets.iter().zip(looks) {
            let expected = Painted {
                coord: look.coord,
                colour: look.colour,
                alpha: look.colour[3],
            };
            assert_eq!(painted[&(*widget as usize)], expected);
        }
    });
}

#[test]
fn detailed_makes_its_strips_hidden_before_the_box_and_draws_the_last_readings_under_its_text() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook_with_strips();
    let mut clock = Clock::new();
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES + 1);
    assert_eq!(
        calls(),
        [
            Call::Find,
            Call::MakeStrips,
            Call::StripsVisible(false),
            Call::Make,
            detailed_line(),
            Call::DrawStrips,
            Call::StripsVisible(true)
        ]
    );
    assert_eq!(
        STRIP_INPUTS_OFF.get() as usize,
        2 * (1 + IN_EACH_BACKING),
        "no strip widget takes the keyboard or the mouse"
    );
    assert_drawn_from_the_meter(&hook, 2);
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES);
    assert_eq!(
        calls(),
        [Call::Find, detailed_line(), Call::DrawStrips],
        "shown strips are drawn again, never shown again"
    );
    assert_drawn_from_the_meter(&hook, 2);
    SPEED_UP.set(Some(State::Off));
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES);
    assert_eq!(calls()[2], Call::DrawStrips);
    assert_drawn_from_the_meter(&hook, 3);
    world.set_worlds(&[FakeNode::World(9)]);
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES);
    assert_eq!(calls()[2], Call::DrawStrips);
    assert_drawn_from_the_meter(&hook, 4);
}

#[test]
fn simple_keeps_the_strips_hidden_and_hides_them_once_when_detailed_ends() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook_with_strips();
    let mut clock = Clock::new();
    let simple_line = || Call::Write("50 FPS   40 TPS".into());
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES + 1);
    assert_eq!(
        calls(),
        [
            Call::Find,
            Call::MakeStrips,
            Call::StripsVisible(false),
            Call::Make,
            simple_line()
        ]
    );
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES);
    assert_eq!(
        calls(),
        [
            Call::Find,
            detailed_line(),
            Call::DrawStrips,
            Call::StripsVisible(true)
        ]
    );
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES);
    assert_eq!(
        calls(),
        [Call::Find, simple_line(), Call::StripsVisible(false)]
    );
    clock.run(&hook, &mut world, Readout::Simple, WINDOW_FRAMES);
    assert_eq!(calls(), [Call::Find, simple_line()], "hidden once");
}

#[test]
fn the_strips_hide_with_the_box_and_show_with_its_next_line() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook_with_strips();
    let mut clock = Clock::new();
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES + 1);
    calls();
    world.hide_hud(true);
    clock.run(&hook, &mut world, Readout::Detailed, 1);
    assert_eq!(
        calls(),
        [Call::Find, Call::Visible(false), Call::StripsVisible(false)]
    );
    clock.run(&hook, &mut world, Readout::Detailed, 2 * WINDOW_FRAMES);
    assert_eq!(calls(), []);
    world.hide_hud(false);
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES);
    assert_eq!(
        calls(),
        [
            Call::Find,
            detailed_line(),
            Call::Visible(true),
            Call::DrawStrips,
            Call::StripsVisible(true)
        ]
    );
    clock.run(&hook, &mut world, Readout::Off, 1);
    assert_eq!(
        calls(),
        [Call::Find, Call::Visible(false), Call::StripsVisible(false)],
        "turned off"
    );
}

#[test]
fn a_rebuilt_hud_gets_new_strips_with_its_new_box() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook_with_strips();
    let mut clock = Clock::new();
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES + 1);
    calls();
    let old = the_backing();
    world.rebuild_hud();
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES);
    assert_eq!(
        calls(),
        [
            Call::Find,
            Call::MakeStrips,
            Call::StripsVisible(false),
            Call::Make,
            detailed_line(),
            Call::DrawStrips,
            Call::StripsVisible(true)
        ]
    );
    assert_ne!(the_backing(), old);
    assert_drawn_from_the_meter(&hook, 2);
}

#[test]
fn strips_gone_with_their_hud_are_not_hidden_and_the_next_line_makes_new_ones() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook_with_strips();
    let mut clock = Clock::new();
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES + 1);
    calls();
    let old = the_backing();
    world.rebuild_hud();
    world.hide_hud(true);
    clock.run(&hook, &mut world, Readout::Detailed, 2 * WINDOW_FRAMES);
    assert_eq!(
        calls(),
        [Call::Find],
        "no box under the new root, so its strips are not touched"
    );
    world.hide_hud(false);
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES);
    assert_eq!(
        calls(),
        [
            Call::Find,
            Call::MakeStrips,
            Call::StripsVisible(false),
            Call::Make,
            detailed_line(),
            Call::DrawStrips,
            Call::StripsVisible(true)
        ]
    );
    assert_ne!(the_backing(), old);
}

#[test]
fn strips_no_longer_under_the_root_are_left_alone() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook_with_strips();
    let mut clock = Clock::new();
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES + 1);
    calls();
    // Something under the root destroyed them, so their widgets may have been freed.
    BACKING_FOUND.set(false);
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES);
    assert_eq!(calls(), [Call::Find, detailed_line()]);
    world.hide_hud(true);
    clock.run(&hook, &mut world, Readout::Detailed, 1);
    assert_eq!(calls(), [Call::Find, Call::Visible(false)]);
}

#[test]
fn text_without_a_size_hides_the_strips_until_it_has_one() {
    fresh();
    let mut world = FakeWorld::new();
    let hook = world.hook_with_strips();
    let mut clock = Clock::new();
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES + 1);
    calls();
    TEXT_SIZE.set([0, 0]);
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES);
    assert_eq!(
        calls(),
        [Call::Find, detailed_line(), Call::StripsVisible(false)]
    );
    TEXT_SIZE.set(TEXT_1080P);
    clock.run(&hook, &mut world, Readout::Detailed, WINDOW_FRAMES);
    assert_eq!(
        calls(),
        [
            Call::Find,
            detailed_line(),
            Call::DrawStrips,
            Call::StripsVisible(true)
        ]
    );
}

#[test]
fn a_strip_widget_of_another_class_turns_the_readout_off_for_the_run_and_says_why() {
    let refused = "performance readout: off for this run, MyGUI made a widget with the vtable 0x9abc, not Widget's";
    for (backing, in_backing, after) in [
        (0x9abc, WIDGET_VTABLE, &[][..]),
        (WIDGET_VTABLE, 0x9abc, &[Call::StripsVisible(false)][..]),
    ] {
        fresh();
        let mut world = FakeWorld::new();
        let hook = world.hook_with_strips();
        MADE_BACKING_VTABLE.set(backing);
        MADE_STRIP_VTABLE.set(in_backing);
        let ((), lines) = log::capture::lines(|| {
            Clock::new().run(&hook, &mut world, Readout::Detailed, 3 * WINDOW_FRAMES);
        });
        let made = calls();
        assert_eq!(made[..2], [Call::Find, Call::MakeStrips]);
        assert_eq!(made[2..], *after, "nothing after the refusal");
        assert_eq!(lines, [refused]);
    }
}

#[test]
fn the_mode_round_trips() {
    for mode in [Readout::Off, Readout::Simple, Readout::Detailed] {
        set_mode(mode);
        assert_eq!(super::mode(), mode);
    }
    set_mode(Readout::Off);
}
