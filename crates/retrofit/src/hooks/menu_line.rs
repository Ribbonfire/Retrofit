//! Retrofit's line in the main menu: its name, version and the state of the physics speed-up, placed directly above
//! the game's own version line at the bottom of the menu, centred and styled the same way.
//!
//! After each main menu update (`hooks::main_menu`), `after_update` reads the menu's root widget (`build::menu_line`)
//! and finds the footer panel and the game's version line by their names in `MainMenu_Bottom.layout`. The line is
//! created in that panel one version-line height above it, with the same width. It follows the version line as the
//! view resizes and is rewritten, in the game's language (`text`), whenever the speed-up state (`speed_up::state`)
//! changes. A rebuilt menu gets a new line.
//!
//! The line is switched off for the rest of the run, with one log message, if a widget is not of the class the layout
//! uses, if the created line's coordinates read back different from those it was created with, or if Retrofit's own
//! code panics. While the footer is missing or has no room above the version line, it waits and logs that once.

mod text;

pub use self::text::TestNotice;

use std::ffi::{CStr, CString, c_void};
use std::mem;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::game::build::{MENU_ROOT_OFFSET, MenuLineSites, WIDGET_COORD_OFFSET};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::main_menu;
use crate::hooks::mygui::{CoordFn, MyGuiCalls, TextLook, check_class};
use crate::language;
use crate::log;
use crate::module::Pinned;
use crate::speed_up::state::{self, State};

/// Names of the footer panel and of the game's version line in the game's layout.
const PANEL_NAME: &CStr = c"BottomPanel";
const VERSION_NAME: &CStr = c"Version";
/// The line's widget name, by which later frames find it again.
const NAME: &CStr = c"Retrofit.MainMenuLine";
/// MyGUI's `Align::Left | Align::Top`. The line keeps its position when the panel resizes; `plan` moves it after the
/// version line instead.
const ANCHOR: u32 = 2 | 8;
/// The version line's style in the game's layout: SM_TextTiny, centred (MyGUI's `Align::Center` is 0), white, with a
/// faint shadow (`TextShadowColour 0 0 0 0.2`).
const LOOK: TextLook = TextLook {
    font: c"SM_TextTiny",
    align: 0,
    colour: [1.0, 1.0, 1.0, 1.0],
    shadow_colour: [0.0, 0.0, 0.0, 0.2],
};
/// Plausibility limits for the version line's coordinates, in pixels. Values outside them were not read from a real
/// widget.
const MAX_SIDE: i32 = 16_384;
const MAX_LINE_HEIGHT: i32 = 512;

static HOOK: OnceLock<Hook> = OnceLock::new();

struct Hook {
    mygui: MyGuiCalls,
    widget_vtable: usize,
    set_coord: CoordFn,
    /// The current physics speed-up state (`speed_up::state::now`).
    speed_up: fn() -> Option<State>,
    /// The game's display language (`language::saved`), read whenever the text is written.
    language: fn() -> Option<String>,
    /// A test build's notice, shown after the speed-up state; `None` in a release build.
    test: Option<TestNotice>,
    state: Mutex<LineState>,
    /// Set once the menu or the line is not what was expected; the line then stays off for the run.
    given_up: AtomicBool,
}

/// The line's state between frames, only touched on the main thread.
#[derive(Debug, Default)]
struct LineState {
    /// The line as last created or updated; `None` before the first one.
    line: Option<Line>,
    /// Whether a wait has been logged.
    wait_said: bool,
}

/// A line in the panel: its widget, its coordinates there and the speed-up state its text shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Line {
    widget: *mut c_void,
    place: [i32; 4],
    speed_up: Option<State>,
}

// SAFETY: the widget is only passed to MyGUI on the game's main thread, from the menu's update. The state sits behind a
// lock only so that it can live in a static.
unsafe impl Send for Line {}

/// The menu's footer after this frame's update.
#[derive(Debug)]
struct Footer {
    panel: *mut c_void,
    /// The version line's coordinates in the panel: left, top, width, height.
    version: [i32; 4],
    /// Retrofit's line in the panel, if it exists.
    line: Option<*mut c_void>,
}

/// Why there is no footer to write to in this frame.
#[derive(Debug, PartialEq, Eq)]
enum NoFooter {
    /// The menu is not built yet.
    NotReady,
    /// Missing in this frame; logged once per run.
    Wait(String),
    /// Not what the game's layout creates; the line stays off for the run.
    Foreign(String),
}

/// This frame's update of the line, which ends up at `place` showing `speed_up`.
#[derive(Debug, PartialEq, Eq)]
struct Change {
    /// The existing line in the panel; `None` to create one at `place`.
    found: Option<*mut c_void>,
    place: [i32; 4],
    /// Whether the existing line moves to `place`.
    moves: bool,
    speed_up: Option<State>,
    /// The new text, set when the line is created or its content changes.
    text: Option<CString>,
}

/// Hooks the main menu's update (through `main_menu::install`) to keep the line, using the functions at `sites`.
/// `pinned` keeps the module loaded for good. `test` is the test build's notice, if any.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`.
pub unsafe fn install(
    pinned: &Pinned,
    image: &Image,
    sites: &MenuLineSites,
    test: Option<TestNotice>,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    // SAFETY: the caller's contract.
    let mygui = unsafe { MyGuiCalls::at(image, &sites.mygui) }.ok_or(InstallError::OutsideImage)?;
    let set_coord = address(sites.set_coord.rva)?;
    HOOK.set(Hook {
        mygui,
        widget_vtable: address(sites.widget_vtable_rva)?,
        // SAFETY: MyGUI's `Widget::setCoord(int, int, int, int)`, which discovery matched against the reference body.
        set_coord: unsafe { mem::transmute::<usize, CoordFn>(set_coord) },
        speed_up: state::now,
        language: language::saved,
        test,
        state: Mutex::new(LineState::default()),
        given_up: AtomicBool::new(false),
    })
    .map_err(|_| InstallError::AlreadyInstalled)?;
    // SAFETY: the caller's contract. `HOOK` is set first, so the menu's update always finds it.
    unsafe {
        main_menu::install(
            pinned,
            image,
            sites.menu_update_slot_rva,
            &sites.menu_update,
        )
    }
}

/// Runs after the main menu's update, on the main thread (see `main_menu`). Does nothing until `install` has run.
///
/// # Safety
/// `menu` is the live MainMenuRootGui whose update just ran.
pub unsafe fn after_update(menu: *mut c_void, _dt: f32) {
    if let Some(hook) = HOOK.get() {
        // SAFETY: the caller's contract.
        unsafe { hook.follow(menu) };
    }
}

impl Hook {
    /// Creates, moves or rewrites the line when needed.
    ///
    /// The pure Rust part, `plan`, runs inside `catch_unwind`, so a panic there only costs the line. The MyGUI calls
    /// stay outside it: a C++ exception reaching `catch_unwind` aborts the process, while outside it the exception
    /// unwinds through these frames into the game, as it would from the game's own calls.
    ///
    /// # Safety
    /// As for `after_update`.
    unsafe fn follow(&self, menu: *mut c_void) {
        if self.given_up.load(Ordering::Relaxed) {
            return;
        }
        let Ok(mut state) = self.state.try_lock() else {
            return;
        };
        // SAFETY: the caller's contract.
        let footer = match unsafe { self.footer(menu) } {
            Ok(footer) => footer,
            Err(NoFooter::NotReady) => return,
            Err(NoFooter::Wait(why)) => return wait(&mut state, &why),
            Err(NoFooter::Foreign(why)) => return self.give_up(&why),
        };
        let speed_up = (self.speed_up)();
        let plan = || {
            plan(
                &mut state,
                &footer,
                speed_up,
                self.language,
                self.test.as_ref(),
            )
        };
        match panic::catch_unwind(AssertUnwindSafe(plan)) {
            // SAFETY: the caller's contract; the change is this frame's and the panel was found in this update.
            Ok(Some(change)) => unsafe { self.carry_out(&mut state, footer.panel, change) },
            Ok(None) => {}
            Err(_) => self.give_up("it panicked"),
        }
    }

    /// Finds the menu's footer, starting from the root pointer the game's GuiBase reads and following the names in the
    /// game's layout.
    ///
    /// # Safety
    /// As for `after_update`.
    unsafe fn footer(&self, menu: *mut c_void) -> Result<Footer, NoFooter> {
        // SAFETY: the caller guarantees a live menu, which holds its root pointer at this offset, verified by
        // discovery (`build::menu_line`).
        let root = unsafe { menu.byte_add(MENU_ROOT_OFFSET).cast::<*mut c_void>().read() };
        if root.is_null() {
            return Err(NoFooter::NotReady);
        }
        let foreign = NoFooter::Foreign;
        // SAFETY: the menu's live root, on the main thread.
        unsafe { check_class(root, self.widget_vtable, "Widget", c"MainMenu") }.map_err(foreign)?;
        // SAFETY: as above.
        let panel = unsafe { self.mygui.find_named(root, PANEL_NAME) };
        if panel.is_null() {
            return Err(NoFooter::Wait("the menu has no BottomPanel".to_owned()));
        }
        // SAFETY: a non-null result of findWidget is a live widget.
        unsafe { check_class(panel, self.widget_vtable, "Widget", PANEL_NAME) }.map_err(foreign)?;
        // SAFETY: as above.
        let version = unsafe { self.mygui.find_text_box(panel, VERSION_NAME) }.map_err(foreign)?;
        let Some(version) = version else {
            return Err(NoFooter::Wait(
                "the menu's BottomPanel has no Version".to_owned(),
            ));
        };
        // SAFETY: as above.
        let line = unsafe { self.mygui.find_text_box(panel, NAME) }.map_err(foreign)?;
        Ok(Footer {
            panel,
            // SAFETY: the live version line.
            version: unsafe { coord_of(version) },
            line,
        })
    }

    /// Applies `change` to `panel` through MyGUI and records the result in `state`. This runs outside `catch_unwind`,
    /// so it must not panic.
    ///
    /// # Safety
    /// `change` was planned in this frame, and its line, if any, is in `panel`, the live footer found in this update.
    /// Call on the main thread.
    unsafe fn carry_out(&self, state: &mut LineState, panel: *mut c_void, change: Change) {
        let [left, top, width, height] = change.place;
        let widget = match change.found {
            Some(widget) => {
                if change.moves {
                    // SAFETY: the caller's contract.
                    unsafe { (self.set_coord)(widget, left, top, width, height) };
                }
                widget
            }
            // SAFETY: as above.
            None => match unsafe { self.make(panel, &change.place) } {
                Ok(widget) => widget,
                Err(why) => return self.give_up(&why),
            },
        };
        if let Some(text) = &change.text {
            // SAFETY: the line, found or created in this update.
            unsafe { self.mygui.write(widget, text) };
        }
        state.line = Some(Line {
            widget,
            place: change.place,
            speed_up: change.speed_up,
        });
    }

    /// Creates the line in `panel` at `place` and reads its coordinates back. If they differ, coordinates read from
    /// widgets cannot be trusted and the line would not sit over the game's version line, so the new widget is hidden
    /// and an error returned.
    ///
    /// # Safety
    /// `panel` is the live footer found in this update. Call on the main thread.
    unsafe fn make(&self, panel: *mut c_void, place: &[i32; 4]) -> Result<*mut c_void, String> {
        // SAFETY: the caller's contract.
        let widget = unsafe { self.mygui.make_text_box(panel, place, ANCHOR, NAME, &LOOK) }?;
        // SAFETY: the line just created.
        let read = unsafe { coord_of(widget) };
        if read != *place {
            // SAFETY: as above.
            unsafe { self.mygui.set_visible(widget, false) };
            return Err(format!(
                "the line's place reads back as {read:?}, not the {place:?} it was made at"
            ));
        }
        log::line("main menu line: made over the game's version line");
        Ok(widget)
    }

    fn give_up(&self, why: &str) {
        if !self.given_up.swap(true, Ordering::Relaxed) {
            log::line(&format!("main menu line: off for this run, {why}"));
        }
    }
}

/// Decides this frame's change to the line from `footer` and the speed-up state. Any new text is in the game's
/// `language` and ends with the `test` build's notice.
fn plan(
    state: &mut LineState,
    footer: &Footer,
    speed_up: Option<State>,
    language: fn() -> Option<String>,
    test: Option<&TestNotice>,
) -> Option<Change> {
    let Some(place) = place_over(footer.version) else {
        let [left, top, width, height] = footer.version;
        wait(
            state,
            &format!(
                "the game's version line is at {left}, {top}, {width} x {height}, with no room over it"
            ),
        );
        return None;
    };
    // A found line that is not the remembered one gets both its position and its text set, as does a new line.
    let kept = state.line.filter(|line| Some(line.widget) == footer.line);
    let (moves, writes) = match kept {
        Some(line) => (line.place != place, line.speed_up != speed_up),
        None => (footer.line.is_some(), true),
    };
    if footer.line.is_some() && !moves && !writes {
        return None;
    }
    Some(Change {
        found: footer.line,
        place,
        moves,
        speed_up,
        text: writes.then(|| text::line(speed_up, language().as_deref(), test)),
    })
}

/// The line's coordinates above the version line at `version` (left, top, width, height in the panel): one line
/// height higher, same width. `None` if `version` is implausible or leaves no room above.
fn place_over(version: [i32; 4]) -> Option<[i32; 4]> {
    let [left, top, width, height] = version;
    let plausible = (-MAX_SIDE..=MAX_SIDE).contains(&left)
        && (1..=MAX_SIDE).contains(&width)
        && (1..=MAX_LINE_HEIGHT).contains(&height)
        && (height..=MAX_SIDE).contains(&top);
    plausible.then(|| [left, top - height, width, height])
}

/// Skips this frame, logging `why` the first time.
fn wait(state: &mut LineState, why: &str) {
    if !state.wait_said {
        state.wait_said = true;
        log::line(&format!("main menu line: waits, {why}"));
    }
}

/// Reads a widget's coordinates in its parent, MyGUI's IntCoord at `WIDGET_COORD_OFFSET` (`build::menu_line`).
///
/// # Safety
/// `widget` is a live MyGUI widget. Call on the main thread.
unsafe fn coord_of(widget: *mut c_void) -> [i32; 4] {
    // SAFETY: the caller's contract; the live widget holds four i32 at this offset, which discovery's digests verify.
    unsafe {
        widget
            .byte_add(WIDGET_COORD_OFFSET)
            .cast::<[i32; 4]>()
            .read_unaligned()
    }
}

#[cfg(test)]
mod tests;
