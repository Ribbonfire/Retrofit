//! The performance readout: frames per second and the game's ticks per second, shown as a line of the game's own HUD
//! text at the top left of a world.
//!
//! PlayState's GUI step slot points at `gui_step`. It runs the game's step, follows the game's pointers from PlayState
//! to its HUD (`build::readout`), counts the frame (`meter`) and, twice a second, writes the line (`text`, `widget`).
//! The line hides whenever the game hides its HUD: the HideGui key, `sm.gui.hideGui`, or a modal GUI such as the pause
//! menu. It is a MyGUI TextBox under the HUD's root, so it is destroyed with the world's HUD and a new one is made
//! under the next root. Detailed mode also draws the last 20 s below the line (`strips`), in widgets made together
//! with the box (`panel`). With `performance_readout=off` a frame costs a few loads and an uncontended lock, plus, on
//! a joining client, the walk over the worlds' physics levels for the Gameplay page; nothing is counted or made.
//!
//! A world whose HUD is not a HudGui2 gets no line, which is logged once per run. If the readout gives up for the run
//! (MyGUI made or holds a widget of an unexpected class, or our code panicked), it leaves the box as it is: the last
//! line stays until the world's HUD is destroyed.

mod labels;
mod levels;
mod meter;
mod panel;
pub mod row;
pub(super) mod status;
mod strips;
mod text;
mod widget;

use std::ffi::{CString, c_void};
use std::mem;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use crate::config::Readout;
use crate::game::build::{
    GUI_MANAGER_OFFSET, HUD_HIDDEN_OFFSET, HUD_ROOT_OFFSET, MANAGER_HUD_OFFSET,
    PLAY_STATE_GUI_OFFSET, ReadoutSites,
};
use crate::game::image::Image;
use crate::game::tick;
use crate::hooks::InstallError;
use crate::hooks::mygui::MyGuiCalls;
use crate::hooks::speed_up_text;
use crate::language;
use crate::log;
use crate::module::Pinned;
use crate::patch::slot;
use crate::speed_up::state::{self, State};
use levels::Levels;
use meter::Meter;
use panel::Panel;
use text::Detail;
use widget::StripCalls;

/// "C-unwind": an exception thrown by the game's own step passes through the detour as if the slot held the game's
/// function.
type StepFn = unsafe extern "C-unwind" fn(play_state: *mut c_void, dt: f32);

static HOOK: OnceLock<Hook> = OnceLock::new();
/// Whether this is a joining client, whose Gameplay page shows the last levels read (`levels_wanted_by`).
static ON_A_CLIENT: OnceLock<fn() -> bool> = OnceLock::new();
/// The readout mode (`set_mode`): set at startup, and by the settings row while the game runs.
static MODE: AtomicU8 = AtomicU8::new(0);

struct Hook {
    /// The game's own step that the slot held.
    step: StepFn,
    hud_vtable: usize,
    tick_counters: usize,
    mygui: MyGuiCalls,
    /// The calls Detailed's strips are made and drawn with (`panel`); `None` if discovery did not find them.
    strips: Option<StripCalls>,
    /// Whether discovery pinned the physics level's offsets (`ReadoutSites::reads_level`). Detailed reads the level
    /// only then.
    reads_level: bool,
    /// The physics speed-up's current state (`speed_up::state::now`), for Detailed.
    speed_up: fn() -> Option<State>,
    /// The game's display language (`language::saved`), for Detailed's text (`Words`).
    language: fn() -> Option<String>,
    state: Mutex<ReadoutState>,
    /// Set once the game turned out to differ from what discovery saw; no line for the rest of the run.
    given_up: AtomicBool,
}

/// State the readout carries from frame to frame, on the main thread.
#[derive(Debug, Default)]
struct ReadoutState {
    meter: Meter,
    /// Whether the box was last shown or hidden; `None` while no box is known. A box destroyed with a rebuilt HUD is
    /// not found the next time it is hidden or written, and writing makes a new one.
    shown: Option<bool>,
    /// The strip widgets made with the last box; used only while their parent is found under the HUD's root.
    panel: Option<Panel>,
    /// Detailed's text in the game's language, with the address of the HUD root whose box it was read for
    /// (`ReadoutState::words`).
    words: Option<(usize, Words)>,
    /// Whether a world with a foreign HUD class has been logged.
    foreign_said: bool,
}

/// Detailed's text in one language.
#[derive(Clone, Copy, Debug)]
struct Words {
    /// The speed-up's text (`speed_up_text::words`).
    speed_up: &'static speed_up_text::Words,
}

impl ReadoutState {
    /// Detailed's text for the box under `root`, in the game's `language`. The language is read on first use after
    /// the box is made or shown again. The game changes language only on its options page, which opens over a hidden
    /// HUD in a world or from the main menu, so text read when the box shows stays valid while it stays shown.
    fn words(&mut self, root: *mut c_void, language: fn() -> Option<String>) -> Words {
        match self.words {
            Some((read_for, words)) if read_for == root as usize => words,
            _ => {
                let language = language();
                let words = Words {
                    speed_up: speed_up_text::words(language.as_deref()),
                };
                self.words = Some((root as usize, words));
                words
            }
        }
    }
}

/// The HUD as the game left it after this step.
struct Hud {
    root: *mut c_void,
    hidden: bool,
}

/// Why there is no HUD to write to.
#[derive(Debug, PartialEq, Eq)]
enum NoHud {
    /// No GUI, manager, HUD or root yet: the world is still loading, or being left.
    NotReady,
    /// The world's HUD has a different class from the one discovery found.
    Foreign(String),
}

/// What a frame does to the box under the HUD's `root`.
#[derive(Debug, PartialEq, Eq)]
enum Change {
    /// The HUD was hidden or the readout turned off, so a shown box is hidden.
    Hide { root: *mut c_void },
    /// A reading is due while the HUD shows. The line is written first and a hidden box shown after, so it never shows
    /// a stale line. Detailed's strips are drawn below it; Simple hides them.
    Write {
        root: *mut c_void,
        line: CString,
        detailed: bool,
    },
}

/// Sets the readout mode from now on.
fn set_mode(mode: Readout) {
    let byte = match mode {
        Readout::Off => 0,
        Readout::Simple => 1,
        Readout::Detailed => 2,
    };
    MODE.store(byte, Ordering::Relaxed);
}

fn mode() -> Readout {
    match MODE.load(Ordering::Relaxed) {
        0 => Readout::Off,
        1 => Readout::Simple,
        _ => Readout::Detailed,
    }
}

/// Points PlayState's GUI step slot at `gui_step`, which `_pinned` keeps loaded for good, and sets `mode`.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`.
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &ReadoutSites,
    mode: Readout,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let game_step = address(sites.play_gui.rva)?;
    let slot = address(sites.play_gui_slot_rva)?;
    // SAFETY: the caller's contract.
    let mygui = unsafe { MyGuiCalls::at(image, &sites.mygui) }.ok_or(InstallError::OutsideImage)?;
    let strips = sites
        .strips
        .as_ref()
        // SAFETY: the caller's contract.
        .and_then(|strips| unsafe { StripCalls::at(image, strips) });
    set_mode(mode);
    HOOK.set(Hook {
        // SAFETY: PlayState's GUI step, found by discovery with the reference body, has this type.
        step: unsafe { mem::transmute::<usize, StepFn>(game_step) },
        hud_vtable: address(sites.hud_vtable_rva)?,
        tick_counters: address(sites.tick_counters_rva)?,
        mygui,
        strips,
        reads_level: sites.reads_level,
        speed_up: state::now,
        language: language::saved,
        state: Mutex::new(ReadoutState::default()),
        given_up: AtomicBool::new(false),
    })
    .map_err(|_| InstallError::AlreadyInstalled)?;
    let detour: StepFn = gui_step;
    // SAFETY: a vtable slot in the exe's .rdata, which stays mapped, holding PlayState's step; the detour has the
    // same signature. HOOK is set first, so the detour always finds it.
    unsafe { slot::swap(slot as *mut usize, game_step, detour as usize) }
        .map_err(InstallError::at("PlayState's GUI step slot"))
}

/// The physics levels the worlds of `play_state` run at; empty while it has no GUI.
///
/// # Safety
/// `play_state` is the live PlayState whose GUI step just ran, on the main thread, with the walk's offsets pinned
/// (`ReadoutSites::reads_level`).
unsafe fn running_levels(play_state: *mut c_void) -> Levels {
    // SAFETY: the caller's contract; the GUI pointer sits at the offset the step reads it from (`build::readout`).
    let gui = unsafe {
        play_state
            .byte_add(PLAY_STATE_GUI_OFFSET)
            .cast::<*const u8>()
            .read()
    };
    if gui.is_null() {
        return Levels::default();
    }
    // SAFETY: the caller's contract, on a live GUI.
    unsafe { levels::running(gui) }
}

/// Has the physics levels read in every mode while `on_a_client` reports a joining client.
pub(crate) fn levels_wanted_by(on_a_client: fn() -> bool) {
    let _ = ON_A_CLIENT.set(on_a_client);
}

/// The game's names for the physics levels read by the last GUI step, as language tags; `None` before a world's step.
pub(crate) fn last_levels_said() -> Option<String> {
    text::levels_said(Levels::last())
}

// # Safety
// Called through PlayState's vtable slot, the way the main loop calls the state's GUI step, on the main thread.
unsafe extern "C-unwind" fn gui_step(play_state: *mut c_void, dt: f32) {
    let Some(hook) = HOOK.get() else {
        return;
    };
    // SAFETY: the game's own step, called as the slot would have called it.
    unsafe { (hook.step)(play_state, dt) };
    // SAFETY: right after the game's step for this PlayState, on the main thread.
    unsafe { hook.after_step(play_state, mode(), Instant::now()) };
}

impl Hook {
    /// Runs after the game's step: counts the frame, and hides or writes the box when due. Our own logic, `plan`, runs
    /// inside `catch_unwind`, so a panic there disables only the readout. The MyGUI calls run outside it: a C++
    /// exception thrown inside `catch_unwind` would abort the process, while outside it unwinds through these frames to
    /// the game as it would from the game's own calls.
    ///
    /// # Safety
    /// `play_state` is the live PlayState whose GUI step just ran; on the main thread.
    unsafe fn after_step(&self, play_state: *mut c_void, mode: Readout, now: Instant) {
        // Read for Detailed, and on a joining client in every mode, even after a give-up since it needs no MyGUI: the
        // client's Gameplay page shows the last levels (`option_rows::host_set`).
        let wanted =
            mode == Readout::Detailed || ON_A_CLIENT.get().is_some_and(|on_a_client| on_a_client());
        let levels = if self.reads_level && wanted {
            // SAFETY: the caller's contract.
            unsafe { running_levels(play_state) }
        } else {
            Levels::default()
        };
        levels.remember();
        if self.given_up.load(Ordering::Relaxed) {
            return;
        }
        let Ok(mut state) = self.state.try_lock() else {
            return;
        };
        let plan = || {
            // SAFETY: the caller's contract.
            unsafe { self.plan(&mut state, play_state, levels, mode, now) }
        };
        match panic::catch_unwind(AssertUnwindSafe(plan)) {
            // SAFETY: this frame's change, under the HUD root read in this step; the caller's contract.
            Ok(Some(change)) => unsafe { self.carry_out(&mut state, change) },
            Ok(None) => {}
            Err(_) => self.give_up("it panicked"),
        }
    }

    /// Decides what this frame does to the box, if anything, and updates the meter and the log. Makes no MyGUI call.
    ///
    /// # Safety
    /// As for `after_step`.
    unsafe fn plan(
        &self,
        state: &mut ReadoutState,
        play_state: *mut c_void,
        levels: Levels,
        mode: Readout,
        now: Instant,
    ) -> Option<Change> {
        if mode == Readout::Off && state.shown != Some(true) {
            state.meter.reset();
            return None;
        }
        // SAFETY: the caller's contract.
        let hud = match unsafe { self.hud(play_state) } {
            Ok(hud) => hud,
            Err(no_hud) => {
                state.meter.reset();
                if let NoHud::Foreign(why) = no_hud
                    && !state.foreign_said
                {
                    state.foreign_said = true;
                    log::line(&format!("performance readout: none in this world, {why}"));
                }
                return None;
            }
        };
        // Frames are counted while the HUD is hidden too, so the next reading covers only its own window.
        let reading = match mode {
            Readout::Off => None,
            // SAFETY: discovery found the counters at this address.
            Readout::Simple | Readout::Detailed => state
                .meter
                .frame(now, unsafe { tick::read(self.tick_counters) }),
        };
        if mode == Readout::Off || hud.hidden {
            return (state.shown == Some(true)).then_some(Change::Hide { root: hud.root });
        }
        let reading = reading?;
        if state.shown != Some(true) {
            state.words = None;
        }
        let detail = (mode == Readout::Detailed).then(|| {
            // The language is read only when there is text to show in it.
            let speed_up = (self.speed_up)().map(|speed_up| {
                speed_up_text::in_readout(speed_up, state.words(hud.root, self.language).speed_up)
            });
            Detail {
                low_fps: state.meter.low_fps(),
                levels,
                speed_up,
            }
        });
        Some(Change::Write {
            root: hud.root,
            line: text::line(&reading, detail.as_ref()),
            detailed: detail.is_some(),
        })
    }

    /// Applies `change` through MyGUI and records the result in `state`. Must not panic: it runs outside
    /// `catch_unwind`.
    ///
    /// # Safety
    /// `change` is this frame's, its root the HUD's live root read in this step; on the main thread.
    unsafe fn carry_out(&self, state: &mut ReadoutState, change: Change) {
        let (root, write) = match &change {
            Change::Hide { root } => (*root, None),
            Change::Write {
                root,
                line,
                detailed,
            } => (*root, Some((line, *detailed))),
        };
        // SAFETY: the caller's contract.
        let widget = match unsafe { widget::find(&self.mygui, root) } {
            Ok(Some(widget)) => widget,
            // The box was destroyed with an earlier root, so there is nothing to hide.
            Ok(None) if write.is_none() => {
                state.shown = None;
                return;
            }
            // SAFETY: as above.
            Ok(None) => match unsafe { self.make(state, root) } {
                Ok(widget) => widget,
                Err(why) => return self.give_up(&why),
            },
            Err(why) => return self.give_up(&why),
        };
        let panel = state
            .panel
            .as_mut()
            // SAFETY: as above.
            .filter(|panel| unsafe { panel.is_under(&self.mygui, root) });
        // SAFETY: the readout's box and its strips, found or made under the live root in this step.
        unsafe {
            match write {
                None => {
                    self.mygui.set_visible(widget, false);
                    state.shown = Some(false);
                    if let Some(panel) = panel {
                        panel.hide(&self.mygui);
                    }
                }
                Some((line, detailed)) => {
                    self.mygui.write(widget, line);
                    if state.shown != Some(true) {
                        self.mygui.set_visible(widget, true);
                        state.shown = Some(true);
                    }
                    // A panel exists only when the strip calls were found.
                    match (panel, &self.strips) {
                        (Some(panel), Some(strips)) if detailed => {
                            let line_count = text::line_count(line);
                            let recent = state.meter.recent();
                            strips.draw_panel(&self.mygui, panel, widget, line_count, recent);
                        }
                        (Some(panel), _) => panel.hide(&self.mygui),
                        (None, _) => {}
                    }
                }
            }
        }
    }

    /// Makes the readout's box under `root`, after its strip widgets so the text draws on top of them.
    ///
    /// # Safety
    /// `root` is the HUD's live root read in this step; on the main thread.
    unsafe fn make(
        &self,
        state: &mut ReadoutState,
        root: *mut c_void,
    ) -> Result<*mut c_void, String> {
        state.panel = match &self.strips {
            // SAFETY: the caller's contract.
            Some(strips) => Some(unsafe { strips.make_panel(&self.mygui, root) }?),
            None => None,
        };
        // SAFETY: as above.
        let widget = unsafe { widget::make(&self.mygui, root) }?;
        log::line("performance readout: made in the world's HUD");
        // MyGUI shows a new child of a visible root.
        state.shown = Some(true);
        Ok(widget)
    }

    /// The HUD the game's step just ran for, reached along the same pointers the game follows.
    ///
    /// # Safety
    /// `play_state` is the live PlayState whose GUI step just ran; on the main thread.
    unsafe fn hud(&self, play_state: *mut c_void) -> Result<Hud, NoHud> {
        // Each offset is pinned by the digest of the function that reads it (`build::readout`).
        let follow = |object: *const u8, offset: usize| {
            // SAFETY: a live object holding a pointer at this offset, by the caller's contract for the first and by
            // the null check before each next one.
            let next = unsafe { object.add(offset).cast::<*const u8>().read() };
            (!next.is_null()).then_some(next).ok_or(NoHud::NotReady)
        };
        let gui = follow(play_state.cast(), PLAY_STATE_GUI_OFFSET)?;
        let manager = follow(gui, GUI_MANAGER_OFFSET)?;
        let hud = follow(manager, MANAGER_HUD_OFFSET)?;
        // SAFETY: a live object's first qword, its vtable.
        let vtable = unsafe { hud.cast::<usize>().read() };
        if vtable != self.hud_vtable {
            return Err(NoHud::Foreign(format!(
                "the world's HUD has the vtable {vtable:#x}, not HudGui2's"
            )));
        }
        let root = follow(hud, HUD_ROOT_OFFSET)?;
        // SAFETY: a byte of the live HudGui2, which the manager's update just wrote on this thread.
        let hidden = unsafe { hud.add(HUD_HIDDEN_OFFSET).read() } != 0;
        Ok(Hud {
            root: root.cast_mut().cast(),
            hidden,
        })
    }

    fn give_up(&self, why: &str) {
        if !self.given_up.swap(true, Ordering::Relaxed) {
            log::line(&format!("performance readout: off for this run, {why}"));
        }
    }
}

#[cfg(test)]
mod tests;
