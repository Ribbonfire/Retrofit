//! Shows Retrofit's notices in the game's own alert line while the player is in a world. The outbox
//! (`hooks::outbox`) marks which messages have such a line; today that is an update the updater downloaded.
//!
//! PlayState's update slot points at `update`, which runs the game's update first. Once the world has been visible for
//! a few seconds after its loading screen lifted (`lift`, fed by PlayState's start and lifted slots) and no other alert
//! is up, it passes the oldest waiting line to InGameGuiManager's alert. That is the same call `sm.gui.displayAlertText`
//! makes: on the main thread, through the manager's single instance, bypassing any callback a script bound to alerts.
//! The game shows the line in its own style for a few seconds. There is one line and no queue, so the next alert the
//! game shows replaces ours.
//!
//! PlayState's start also tells the speed-up which world is starting (`speed_up::worlds`), by the save path in the
//! start info, before the game's start creates the world's Lua states.

mod lift;

use std::ffi::{CStr, c_void};
use std::mem;
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::game::build::editor_play::state::{SAVE_PATH, START_INFO};
use crate::game::build::{
    ALERT_TEXT_SLOT, AlertSites, HUD_ALERT_SECONDS_OFFSET, MANAGER_HUD_OFFSET,
};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::msvc::MsvcString;
use crate::hooks::outbox::{Outbox, Screen};
use crate::log;
use crate::module::Pinned;
use crate::patch::slot;
use lift::Lift;

/// How long the line stays up: twice the game's default of 4 s, since Retrofit's line is longer than most of the game's.
const SECONDS: f32 = 8.0;
/// How long a world must be visible after its loading screen lifted before the line is set. This is past the screen's
/// fade-out, so the player actually sees the line.
const AFTER_LIFT_SECONDS: f32 = 3.0;

/// "C-unwind" so that a C++ exception thrown by the game's function unwinds through the detour just as it would if the
/// slot still held the game's function.
type UpdateFn = unsafe extern "C-unwind" fn(state: *mut c_void, dt: f32);
/// PlayState's start and its lifted handler.
type StateFn = unsafe extern "C-unwind" fn(state: *mut c_void);
type AlertFn = unsafe extern "C" fn(
    manager: *mut c_void,
    text: *const MsvcString,
    seconds: f32,
    via_callback: bool,
);

static HOOK: OnceLock<Hook> = OnceLock::new();
/// Whether the world is behind its loading screen, and how long it has been visible since the screen lifted.
static LIFT: Lift = Lift::new();

struct Hook {
    /// The game's functions the three slots held before the swap.
    update: UpdateFn,
    start: StateFn,
    lifted: StateFn,
    alert: Alert,
    outbox: &'static Outbox,
    /// Whether the start info's save path is known to sit at `SAVE_PATH` (`AlertSites::save_path_pinned`).
    save_path_pinned: bool,
    /// Set once the game turns out not to match what discovery found; no more lines are set in this run.
    given_up: AtomicBool,
}

/// Absolute addresses in the loaded exe that the line is set through.
struct Alert {
    /// `g_contraptionInGameGuiManager`.
    instance: usize,
    manager_vtable: usize,
    alert_text: usize,
    hud_vtable: usize,
}

/// Points PlayState's start, lifted and update slots at `start`, `lifted` and `update` (which `_pinned` keeps loaded
/// for the life of the process) and opens `outbox` to worlds.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`.
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &AlertSites,
    outbox: &'static Outbox,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let game_start = address(sites.play_start.rva)?;
    let game_lifted = address(sites.play_lifted.rva)?;
    let game_update = address(sites.play_update.rva)?;
    let start_detour: StateFn = start;
    let lifted_detour: StateFn = lifted;
    let update_detour: UpdateFn = update;
    // (name, slot address, game function it holds, detour). Update goes last: it is the only reader of LIFT and takes
    // lines from the outbox, so it is swapped in only after both of LIFT's writers. If a swap fails, the earlier ones
    // stay in place, which is harmless: they only cover or lift LIFT and then call the game's function.
    let swaps = [
        (
            "start",
            address(sites.play_start_slot_rva)?,
            game_start,
            start_detour as usize,
        ),
        (
            "lifted",
            address(sites.play_lifted_slot_rva)?,
            game_lifted,
            lifted_detour as usize,
        ),
        (
            "update",
            address(sites.play_update_slot_rva)?,
            game_update,
            update_detour as usize,
        ),
    ];
    let alert = Alert {
        instance: address(sites.manager_instance_rva)?,
        manager_vtable: address(sites.manager_vtable_rva)?,
        alert_text: address(sites.alert_text.rva)?,
        hud_vtable: address(sites.hud_vtable_rva)?,
    };
    // SAFETY: PlayState's functions, whose bodies discovery matched against the reference build; they have these
    // signatures.
    let (update_fn, start_fn, lifted_fn) = unsafe {
        (
            mem::transmute::<usize, UpdateFn>(game_update),
            mem::transmute::<usize, StateFn>(game_start),
            mem::transmute::<usize, StateFn>(game_lifted),
        )
    };
    HOOK.set(Hook {
        update: update_fn,
        start: start_fn,
        lifted: lifted_fn,
        alert,
        outbox,
        save_path_pinned: sites.save_path_pinned,
        given_up: AtomicBool::new(false),
    })
    .map_err(|_| InstallError::AlreadyInstalled)?;
    for (name, slot, game, detour) in swaps {
        // SAFETY: a vtable slot in the exe's .rdata, which stays mapped, holding PlayState's function; the detour has
        // the same signature. HOOK is already set, so the detour always finds it.
        unsafe { slot::swap(slot as *mut usize, game, detour) }
            .map_err(InstallError::at(&format!("PlayState's {name} slot")))?;
    }
    outbox.open(Screen::World, None);
    Ok(())
}

// # Safety
// Called through PlayState's vtable slot on the main thread, when Contraption's state switch starts the new state.
unsafe extern "C-unwind" fn start(state: *mut c_void) {
    LIFT.cover();
    if let Some(hook) = HOOK.get() {
        if hook.save_path_pinned {
            // SAFETY: the PlayState being started, whose start info the game has filled.
            let save = unsafe { save_path(state) };
            // If this panics, the speed-ups stay as they were and the game's start still runs.
            let _ = panic::catch_unwind(|| crate::speed_up::worlds::entered(save));
        }
        // SAFETY: the game's own start, called as the slot would have called it.
        unsafe { (hook.start)(state) };
    }
}

/// The path of the save the starting world is loaded from (":memory:" for a game without a save file), or `None` when
/// there is no start info or its path is empty.
///
/// # Safety
/// `state` is a live GameState whose start info, if it has one, was filled by the game.
unsafe fn save_path(state: *mut c_void) -> Option<PathBuf> {
    // SAFETY: a GameState's shared start info pointer, null when it has none.
    let info = unsafe { *state.cast::<u8>().add(START_INFO).cast::<*const u8>() };
    if info.is_null() {
        return None;
    }
    // SAFETY: the std::string at `SAVE_PATH`, written by the game's fill and kept alive with the start info.
    let path = unsafe { (*info.add(SAVE_PATH).cast::<MsvcString>()).bytes() };
    crate::speed_up::worlds::path_of(path)
}

// # Safety
// Called through PlayState's vtable slot on the main thread, once the main loop has hidden the loading screen. The
// screen is already gone, so the world is uncovered before the game's handler runs: if the scripts' callback inside it
// throws, the world still counts as uncovered.
unsafe extern "C-unwind" fn lifted(state: *mut c_void) {
    LIFT.lift();
    if let Some(hook) = HOOK.get() {
        // SAFETY: the game's own handler, called as the slot would have called it.
        unsafe { (hook.lifted)(state) };
    }
}

// # Safety
// Called through PlayState's vtable slot on the main thread, once per frame from the main loop.
unsafe extern "C-unwind" fn update(state: *mut c_void, dt: f32) {
    let Some(hook) = HOOK.get() else {
        return;
    };
    // SAFETY: the game's own update, called as the slot would have called it.
    unsafe { (hook.update)(state, dt) };
    // The game's update has already run, so a panic here costs only the line.
    let _ = panic::catch_unwind(AssertUnwindSafe(|| {
        if let Some(shown_for) = LIFT.step(dt) {
            crate::trial::in_world(shown_for);
            hook.after_update(shown_for);
        }
    }));
}

/// The manager, its HUD and the manager's alert function, read fresh for one update.
struct Target {
    manager: *mut c_void,
    hud: *const u8,
    alert: AlertFn,
}

/// Why the line cannot be set now.
#[derive(Debug, PartialEq, Eq)]
enum NotNow {
    /// No manager or no HUD: the world is still being built, or being torn down.
    NotReady,
    /// The game does not match what discovery found.
    Foreign(String),
}

impl Hook {
    // Runs after the game's update on the main thread, `shown_for` seconds after the loading screen lifted. Sets the
    // oldest waiting line once the world has been visible long enough and no other alert is up.
    fn after_update(&self, shown_for: f32) {
        if self.given_up.load(Ordering::Relaxed) {
            return;
        }
        // SAFETY: on the main thread, from PlayState's update, with the addresses discovery found.
        let target = match unsafe { self.alert.target() } {
            Ok(target) => target,
            Err(NotNow::NotReady) => return,
            Err(NotNow::Foreign(why)) => {
                self.given_up.store(true, Ordering::Relaxed);
                self.outbox.close(Screen::World);
                let rest = if self.outbox.is_open(Screen::Menu) {
                    "the main menu shows what waits"
                } else {
                    "the main menu is not hooked either"
                };
                log::line(&format!("world notice: none in this run, {why}; {rest}"));
                return;
            }
        };
        // SAFETY: a live HudGui2 with its alert seconds at this offset, both pinned by the digests.
        if shown_for < AFTER_LIFT_SECONDS || unsafe { Alert::seconds_left(target.hud) } > 0.0 {
            return;
        }
        let Some(message) = self.outbox.take(Screen::World) else {
            return;
        };
        let line = message
            .alert
            .as_deref()
            .expect("the outbox gives a world only messages with a line");
        // SAFETY: as above; `target` was read in this update, after the game's own.
        unsafe { Alert::set(&target, line) };
        log::line("world notice: shown in the world's alert line");
        self.outbox.shown(&message.popup);
    }
}

impl Alert {
    /// The manager, its HUD and its alert function, when the world has both objects and they match what discovery
    /// found.
    ///
    /// # Safety
    /// `instance` is a pointer cell in the loaded exe's .data; called from PlayState's update on the main thread.
    unsafe fn target(&self) -> Result<Target, NotNow> {
        // SAFETY: the caller's contract. The manager's destructor clears this cell and no other code writes it, so a
        // manager read here is live, provided the game frees it on the main thread where the rest of its GUI code
        // runs. That last part is assumed, not traced in the exe.
        let manager = unsafe { (self.instance as *const *const usize).read_volatile() };
        if manager.is_null() {
            return Err(NotNow::NotReady);
        }
        // SAFETY: a live object's first qword, its vtable.
        let vtable = unsafe { manager.read() };
        if vtable != self.manager_vtable {
            return Err(NotNow::Foreign(format!(
                "InGameGuiManager's instance has the vtable {vtable:#x}, not its class's"
            )));
        }
        // SAFETY: the class's vtable, whose slots discovery read.
        let alert = unsafe {
            (vtable as *const usize)
                .add(ALERT_TEXT_SLOT as usize)
                .read()
        };
        if alert != self.alert_text {
            return Err(NotNow::Foreign(format!(
                "InGameGuiManager's alert slot holds {alert:#x}, not the game's (another module hooked it)"
            )));
        }
        // SAFETY: the manager's shared pointer to its HUD (first qword: the object), at an offset the alert's digest
        // pins. The game stores it only once the HUD is built.
        let hud = unsafe {
            manager
                .byte_add(MANAGER_HUD_OFFSET)
                .cast::<*const u8>()
                .read()
        };
        if hud.is_null() {
            return Err(NotNow::NotReady);
        }
        // SAFETY: a live object's first qword, its vtable.
        let hud_vtable = unsafe { hud.cast::<usize>().read() };
        if hud_vtable != self.hud_vtable {
            return Err(NotNow::Foreign(format!(
                "InGameGuiManager's HUD has the vtable {hud_vtable:#x}, not HudGui2's"
            )));
        }
        Ok(Target {
            manager: manager.cast_mut().cast(),
            hud,
            // SAFETY: the game's alert, whose body discovery matched against the reference build; it has this
            // signature.
            alert: unsafe { mem::transmute::<usize, AlertFn>(alert) },
        })
    }

    /// Seconds left on the HUD's alert line; zero once it has faded out.
    ///
    /// # Safety
    /// `hud` is a live HudGui2.
    unsafe fn seconds_left(hud: *const u8) -> f32 {
        // SAFETY: the caller's contract. The timer step writes this f32 on the main thread, the same thread that reads
        // it here.
        unsafe { hud.add(HUD_ALERT_SECONDS_OFFSET).cast::<f32>().read() }
    }

    /// Sets the HUD's alert line to `line` for `SECONDS`, as `sm.gui.displayAlertText` does with no callback.
    ///
    /// # Safety
    /// `target` came from `Alert::target` in this update, on the main thread.
    unsafe fn set(target: &Target, line: &CStr) {
        let text = MsvcString::over(line);
        // SAFETY: a live manager and a string the alert copies before returning. `false` writes the HUD directly, so
        // no script callback runs.
        unsafe { (target.alert)(target.manager, &text, SECONDS, false) };
    }
}

#[cfg(test)]
mod tests;
