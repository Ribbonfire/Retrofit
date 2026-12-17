//! Big worlds in the World Builder (`game::build::big_maps`).
//!
//! The editor's SetCentre call goes through `centre`. For a world wider than 64 cells a side, the surface is centred
//! on the point the camera looks at and its ground and objects use the game's own streaming window around that point,
//! so the render scene keeps the cells near the camera and drops the far ones, as it does around a player. A world
//! that fits keeps the game's drawing untouched. WorldData's load accepts worlds up to 256 cells a side
//! (`size_check`).
//!
//! No world data is read or written here: the map stays whole in memory and in its file, and only what is drawn
//! follows the camera. The window reaches as far as the editor's draw distance (`reach`), and the camera's far plane
//! moves out with it (`far`). In play, a World Builder world of more than 1024 cells is streamed rather than static
//! terrain (`streamed`): its ground loads around the players as Survival's does, and whatever stands far from every
//! player is frozen until one comes near.

mod far;
mod new_world;
mod reach;
mod size_check;
mod streamed;
mod window;

use std::ops::Range;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use self::size_check::Targets;
use self::window::{Bounds, Opened, PARTS, Switched};
use crate::game::build::{BigMapsSites, editor};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::maps::far_plane;
use crate::module::Pinned;
use crate::patch::call;
use crate::{kill_switch, log};

/// `void SetCentre(surface, int x, int y)`. "C-unwind" so a C++ exception thrown by the game passes through.
type SetCentreFn = unsafe extern "C-unwind" fn(surface: *mut u8, x: i32, y: i32);

static HOOK: OnceLock<Hook> = OnceLock::new();
/// Read by the size-check stub. Set, worlds up to 256 cells a side open; clear, the game's limit of 64 applies.
static WIDE: AtomicBool = AtomicBool::new(false);
/// Set when our code panics; the editor then draws as the game does for the rest of the run.
static BROKEN: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<State> = Mutex::new(State::new());

struct Hook {
    set_centre: SetCentreFn,
    /// Address of the exe's pointer to the editor instance.
    editor: usize,
}

/// Owned by the editor's update thread: the switched parts, the camera's far plane and the last logged world.
struct State {
    switched: Switched,
    far: far_plane::Plane,
    world: [i32; 4],
    said_other: bool,
}

impl State {
    const fn new() -> Self {
        Self {
            switched: Switched::new(),
            far: far_plane::Plane::new(
                editor::GAME_FAR_METRES,
                "big maps: the editor's camera",
                "the window's far corner",
            ),
            world: [0; 4],
            said_other: false,
        }
    }

    // Returns the world's bounds and logs them when they change.
    fn note(&mut self, raw: [i32; 4]) -> Option<Bounds> {
        let bounds = Bounds::of(raw);
        if raw != self.world {
            self.world = raw;
            self.said_other = false;
            if let Some(line) = world_line(raw, bounds) {
                log::line(&line);
            }
        }
        bounds
    }
}

pub use self::new_world::install as install_new_world;
pub use self::reach::{
    DEFAULT_METRES as DEFAULT_DRAW_METRES, METRES as DRAW_METRES, OBJECTS_MOST_METRES,
    distance as draw_distance, install as install_reach, set_distance as set_draw_distance,
};
pub use self::streamed::install as install_streamed;

/// Retargets the editor's SetCentre call and replaces WorldData's size checks, with code that `_pinned` keeps loaded
/// for good. Returns the address range of the size-check stub.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs that code yet
/// (`call::retarget`, `code::write_jump`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &BigMapsSites,
) -> Result<Range<usize>, InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let checks = sites.size_checks().ok_or(InstallError::Shape(
        "the bytes found for WorldData's size checks are not those checks",
    ))?;
    let call_site = address(sites.centre_call.rva)?;
    let set_centre = address(sites.set_centre.rva)?;
    let size_site = address(sites.size_checks.rva)?;
    let targets = Targets {
        wide: WIDE.as_ptr() as usize,
        resume: size_site + sites.size_checks.bytes.len(),
        refuse: address(checks.refuse_rva)?,
    };
    let hook = Hook {
        // SAFETY: the address is the game's SetCentre, which discovery matched against the reference body.
        set_centre: unsafe { std::mem::transmute::<usize, SetCentreFn>(set_centre) },
        editor: address(sites.editor_instance_rva)?,
    };
    HOOK.set(hook).map_err(|_| InstallError::AlreadyInstalled)?;
    WIDE.store(true, Ordering::SeqCst);
    let detour: SetCentreFn = centre;
    // The call goes first: the size checks alone would open big worlds for the editor to draw whole.
    // SAFETY: the verified call in the exe's code, which stays loaded; no thread runs it yet (the caller's contract);
    // the detour takes SetCentre's arguments and passes them on.
    unsafe { call::retarget(call_site as *mut u8, set_centre, detour as usize) }
        .map_err(InstallError::at("the editor's centre call"))?;
    // SAFETY: the check bytes are the ones discovery read in the exe's code, and no branch of the load lands inside
    // them (the load's digest pins its branches); no thread runs them yet (the caller's contract).
    let size_checks =
        unsafe { size_check::replace(size_site, &sites.size_checks.bytes, checks, targets) }?;
    // A kill switch that tripped before WIDE was set had nothing to give back yet.
    if kill_switch::tripped() {
        give_back();
    }
    Ok(size_checks)
}

/// Hands everything back to the game once the kill switch trips: its size checks from the next world opened, its
/// drawing from the editor's next frame, and static terrain from the next world entered. A big world that is already
/// open stays open.
pub fn give_back() {
    WIDE.store(false, Ordering::SeqCst);
    reach::forget();
    streamed::give_back();
}

fn installed() -> &'static Hook {
    // The detour is reached only through a call retargeted after HOOK was set. Without SetCentre there is nothing to
    // forward to.
    HOOK.get().unwrap_or_else(|| std::process::abort())
}

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

// Runs our side of the hook. A panic turns the feature off but never skips the game's call.
fn guarded<T>(fallback: T, ours: impl FnOnce() -> T) -> T {
    panic::catch_unwind(AssertUnwindSafe(ours)).unwrap_or_else(|_| {
        if !BROKEN.swap(true, Ordering::Relaxed) {
            log::line(
                "big maps: off for this run, Retrofit's code panicked; the editor draws as the game does",
            );
        }
        fallback
    })
}

// # Safety
// Called through the editor's retargeted call, with SetCentre's arguments, on the thread that runs the editor's update.
unsafe extern "C-unwind" fn centre(surface: *mut u8, x: i32, y: i32) {
    let hook = installed();
    // SAFETY: the exe's own pointer to the editor's instance, live while its update runs this, read where the update
    // reads it.
    let editor = unsafe { (hook.editor as *const *const u8).read() };
    // SAFETY: we are in the editor's update, after the click that hid the new-world window. Kept outside `guarded`
    // because MyGUI may throw.
    unsafe { new_world::frame(editor) };
    // SAFETY: the editor's update runs this, so its instance is live.
    let wanted = guarded(None, || unsafe { hook.centre_for() });
    let (x, y) = wanted.map_or((x, y), |(centre, _)| centre);
    // SAFETY: the game's SetCentre with the game's surface; it waits for the surface's parts to finish their update.
    unsafe { (hook.set_centre)(surface, x, y) };
    // SAFETY: the editor's surface, whose parts SetCentre has just waited for.
    guarded((), || unsafe {
        settle(surface, wanted.map(|(_, bounds)| bounds))
    });
}

impl Hook {
    // The centre and bounds for a world that needs the window; `None` keeps the game's centre.
    //
    // # Safety
    // The editor's update is running.
    unsafe fn centre_for(&self) -> Option<((i32, i32), Bounds)> {
        // SAFETY: the exe's own pointer to the instance, read where the update reads it.
        let instance = unsafe { (self.editor as *const usize).read() };
        if instance == 0 {
            return None;
        }
        let mut state = state();
        if BROKEN.load(Ordering::Relaxed) || kill_switch::tripped() {
            // SAFETY: the live instance (the caller's contract).
            unsafe { move_far(instance, &mut state, None) };
            return None;
        }
        // SAFETY: the live instance; the bounds offset is pinned by the digest of the world-open code.
        let raw = unsafe { ((instance + editor::BOUNDS) as *const [i32; 4]).read_unaligned() };
        let Some(bounds) = state.note(raw).filter(Bounds::needs_window) else {
            // SAFETY: as above.
            unsafe { move_far(instance, &mut state, None) };
            return None;
        };
        // SAFETY: the live instance, which holds the camera's target as two floats and its eye as three
        // (`build::big_maps`).
        let (target, eye) = unsafe {
            (
                ((instance + editor::TARGET) as *const [f32; 2]).read_unaligned(),
                ((instance + editor::EYE) as *const [f32; 3]).read_unaligned(),
            )
        };
        let centre = bounds.centre(target);
        let wanted = far::needed(eye, centre, bounds, reach::distance());
        // SAFETY: as above.
        unsafe { move_far(instance, &mut state, Some(wanted)) };
        Some((centre, bounds))
    }
}

// Sets the editor camera's far plane on `instance` to `wanted`, or back to the game's with `None`, as
// `far_plane::Plane` decides.
//
// # Safety
// `instance` is the live editor's, on its update's thread.
unsafe fn move_far(instance: usize, state: &mut State, wanted: Option<f32>) {
    // SAFETY: the caller's contract; the editor's constructor stores the far plane at this offset
    // (`build::big_maps`).
    unsafe {
        state
            .far
            .settle(instance, (instance + editor::FAR) as *mut f32, wanted)
    };
}

// Opens the window on the surface's parts, with the editor's reach inside `window`'s bounds, or closes the window an
// earlier call opened.
//
// # Safety
// `surface` is the editor's, on its update's thread, while no update of its parts runs.
unsafe fn settle(surface: *mut u8, window: Option<Bounds>) {
    let mut state = state();
    let Some(bounds) = window else {
        reach::forget();
        // SAFETY: the caller's contract.
        unsafe { state.switched.close(surface) };
        return;
    };
    // SAFETY: the caller's contract.
    unsafe { reach::follow(surface, bounds) };
    // SAFETY: the caller's contract.
    let opened = unsafe { state.switched.open(surface) };
    for (part, opened) in PARTS.iter().zip(opened) {
        if let Opened::Other(mode) = opened
            && !state.said_other
        {
            state.said_other = true;
            log::line(&format!(
                "big maps: the mode of the {} is {mode}, neither the editor's nor the window; left as the game has it",
                part.name
            ));
        }
    }
}

// The log line for a world the editor opened; `None` for the empty bounds before the first one.
fn world_line(raw: [i32; 4], bounds: Option<Bounds>) -> Option<String> {
    Some(match bounds {
        Some(bounds) if bounds.needs_window() => format!(
            "big maps: a {} x {} world in the editor; its ground and objects load round the camera",
            bounds.width(),
            bounds.height()
        ),
        Some(bounds) => format!(
            "big maps: a {} x {} world in the editor, drawn whole as the game draws it",
            bounds.width(),
            bounds.height()
        ),
        None if raw == [0; 4] => return None,
        None => format!(
            "big maps: the editor's bounds {raw:?} are no world the engine holds; the game's drawing stays"
        ),
    })
}

#[cfg(test)]
mod tests;
