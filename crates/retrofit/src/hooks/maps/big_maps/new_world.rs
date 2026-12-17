//! Typed world sizes in the World Builder's New World window.
//!
//! After the game's last size button, "32 x 32", the window gets Retrofit's row of side boxes and a Create button
//! (`hooks::maps::size_row`). Create's click takes the game's own path, the "unsaved changes" prompt included, to
//! NewWorld with `CUSTOM_SIZE`, which the detour reads as the boxes' sides and turns into the world's bounds.
//!
//! Worlds are square, 1 to 256 cells a side. The game's terrain script fences and fades a world by its x bounds on
//! both axes, so a world that is not square plays wrong without Retrofit; each editor frame, a side typed in one box
//! is copied to the other (`size_row::mirror`). A side outside 1..256 makes no world: its box is set to the nearer
//! limit and the note under Create says why. The click hides the window once NewWorld returns, so it is shown again
//! on the editor's next frame.
//!
//! The frame touches the boxes only while the editor it runs for still holds the window they are in
//! (`EDITOR_WINDOW`). The editor builds its window once and every window built goes through `last_button`, so the
//! window the editor holds is either the one with these boxes or one without a row.

use std::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;

use crate::game::build::editor_play::editor::CORE;
use crate::game::build::{
    EDITOR_WINDOW, MOST_CELLS, NewWorldSites, WHOLE_MOST_CELLS, editor, new_world_window,
};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::maps::size_row::{
    self, CUSTOM_SIZE, Kept, Limits, MakeButtonFn, Refusal, Row, Sides, Window, widget_at,
};
use crate::patch::call;
use crate::{kill_switch, log};

type NewWorldFn = unsafe extern "C-unwind" fn(editor: *mut u8, size: i32);
type ResetFn = unsafe extern "C-unwind" fn(world: *mut c_void, least: u64, past: u64);

/// The note under Create: the sides it accepts, and that a world of any of them plays in a game without Retrofit
/// (tested with 256 x 256). Only the game's own editor refuses a world past 64: its WorldData load opens no file past
/// 32 cells from the origin (`build::big_maps`). No line is longer than the refused-Create text, which fits in the
/// window.
const NOTE: &CStr = c"Square sides 1 to 256;\nplays without Retrofit";
const LIMITS: Limits = Limits {
    most: MOST_CELLS,
    default: 64,
};
static KEPT: Kept = Kept::new(Window {
    name: "big maps: the New World window",
    widget: new_world_window::WIDGET,
    buttons: new_world_window::BUTTONS,
    limits: LIMITS,
    note: NOTE,
});

static HOOK: OnceLock<Hook> = OnceLock::new();

struct Hook {
    row: Row,
    new_world: NewWorldFn,
    reset_world: ResetFn,
}

/// Retargets the window's last button call and both clicks' NewWorld calls.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs that code yet
/// (`call::retarget`).
pub unsafe fn install(image: &Image, sites: &NewWorldSites) -> Result<(), InstallError> {
    let address = |rva: u32| image.place(rva).ok_or(InstallError::OutsideImage);
    let make_button = address(sites.make_button.rva)?;
    let new_world = address(sites.new_world.rva)?;
    // SAFETY: the functions discovery matched against the reference bodies, with these signatures; likewise the
    // row's.
    let hook = unsafe {
        Hook {
            row: Row::at(image, &sites.row, sites.make_button.rva)
                .ok_or(InstallError::OutsideImage)?,
            new_world: std::mem::transmute::<usize, NewWorldFn>(new_world),
            reset_world: std::mem::transmute::<usize, ResetFn>(address(sites.reset_world.rva)?),
        }
    };
    let button_site = address(sites.last_button_call.rva)? as *mut u8;
    let click_site = address(sites.click_call.rva)? as *mut u8;
    let prompt_site = address(sites.prompt_call.rva)? as *mut u8;
    HOOK.set(hook).map_err(|_| InstallError::AlreadyInstalled)?;
    let button: MakeButtonFn = last_button;
    let made: NewWorldFn = make_world;
    // SAFETY: the verified calls in the exe's code, which stays loaded; no thread runs them yet (the caller's
    // contract); each detour takes its callee's arguments and returns as it does. NewWorld goes first, so a row whose
    // Create does nothing is never shown.
    unsafe { call::retarget_all(&[click_site, prompt_site], new_world, made as usize) }
        .map_err(InstallError::at("the clicks' NewWorld calls"))?;
    // SAFETY: as above.
    unsafe { call::retarget(button_site, make_button, button as usize) }
        .map_err(InstallError::at("the window's last button call"))
}

fn installed() -> &'static Hook {
    // The detours are reached only through calls retargeted after HOOK was set.
    HOOK.get().unwrap_or_else(|| std::process::abort())
}

// # Safety
// Called through the window's retargeted call, with the button maker's arguments, on the main thread.
unsafe extern "C-unwind" fn last_button(
    rows: *mut u8,
    label: *const c_char,
    size: i32,
) -> *mut c_void {
    let hook = installed();
    // SAFETY: the caller's contract.
    let last = unsafe { (hook.row.make_button)(rows, label, size) };
    // SAFETY: the maker's rows, live for the whole call that builds the window.
    unsafe { KEPT.made(&hook.row, rows) };
    last
}

/// The editor's frame for its New World window (`Kept::frame`).
///
/// # Safety
/// `editor` is the live editor's instance or null, on the thread that runs its update, outside a click.
pub unsafe fn frame(editor: *const u8) {
    // Runs on every editor frame, whether or not the window hook was installed.
    let Some(hook) = HOOK.get() else {
        return;
    };
    if editor.is_null() {
        return;
    }
    // SAFETY: the live editor, which holds its window at this offset (pinned by the digest of the code that stores
    // it).
    let window = unsafe { editor.add(EDITOR_WINDOW).cast::<usize>().read() };
    // SAFETY: the editor's live window, if any, and its two widgets, which the click has just hidden.
    unsafe {
        KEPT.frame(&hook.row, window, |window| {
            for at in [new_world_window::WIDGET, new_world_window::SHOWN_WITH] {
                size_row::show(widget_at(window, at));
            }
        });
    }
}

// # Safety
// Called through a click's retargeted call, with NewWorld's arguments, on the main thread.
unsafe extern "C-unwind" fn make_world(editor: *mut u8, size: i32) {
    let hook = installed();
    if size != CUSTOM_SIZE {
        // SAFETY: the caller's contract.
        return unsafe { (hook.new_world)(editor, size) };
    }
    // SAFETY: on the main thread, inside Create's click.
    let mut sides = unsafe { KEPT.create(&hook.row) };
    if sides.refusal().is_some() {
        log::line(&line(sides));
        return;
    }
    if kill_switch::tripped() {
        sides = sides.at_most(WHOLE_MOST_CELLS);
    }
    let (least, past) = bounds(sides);
    // SAFETY: the editor NewWorld was called with; its core and bounds are at the offsets NewWorld's digest pins.
    unsafe {
        let core = editor.add(CORE).cast::<*mut c_void>().read();
        (hook.reset_world)(core, pack(least), pack(past));
        editor
            .add(editor::BOUNDS)
            .cast::<[i32; 4]>()
            .write_unaligned([least[0], past[0], least[1], past[1]]);
    }
    log::line(&line(sides));
}

/// The first cell and one past the last, for x and y: half a side each way from the origin with the odd cell on the
/// positive side, as in the game's own sizes (32 cells: -16 to 16).
fn bounds(sides: Sides) -> ([i32; 2], [i32; 2]) {
    let half = |cells: i32| (-(cells / 2), cells - cells / 2);
    let (x, y) = (half(sides.width.cells), half(sides.height.cells));
    ([x.0, y.0], [x.1, y.1])
}

/// The log line for a created world or a refused Create.
fn line(sides: Sides) -> String {
    let (width, height) = (sides.width.cells, sides.height.cells);
    let head = match sides.refusal() {
        Some(Refusal::Past(_)) => format!(
            "big maps: no world from the New World window, a side was past 1..{MOST_CELLS}; the boxes now hold \
             {width} x {height}"
        ),
        Some(Refusal::Unequal) => format!(
            "big maps: no world from the New World window, its sides {width} x {height} differ and only a square \
             is made"
        ),
        None => format!("big maps: a new {width} x {height} world from the New World window"),
    };
    head + &sides.notes(MOST_CELLS)
}

// An IntVector2 passed by value: x in the low half.
fn pack([x, y]: [i32; 2]) -> u64 {
    u64::from(x as u32) | (u64::from(y as u32) << 32)
}

#[cfg(test)]
mod tests;
