//! Typed tile sizes in the Tile Builder's New Tile window.
//!
//! The game's five buttons, Small to XXL, are relabelled with the size they make, "1 x 1" to "16 x 16", and after the
//! last one comes Retrofit's row of side boxes and Create (`hooks::maps::size_row`), each side 1 to 64. Create's click
//! calls the editor's new-tile request with `CUSTOM_SIZE`, which the detour replaces with the boxes' sides; the
//! request then takes the game's own path, the "unsaved changes" prompt included.
//!
//! Tiles are square only. The game's tile loader walks a tile's cells by its height where it means its width, so a
//! tile taller than wide does not load again, and the World Builder treats every tile as square. Each Tile Builder
//! frame, a side typed in one box is copied to the other (`size_row::mirror`). A side outside 1..64 makes no tile: its
//! box is set to the nearer limit and the note under Create says why. The click hides the window once the request
//! returns, so it is shown again on the Tile Builder's next frame.
//!
//! The frame touches the boxes only while the TileEditor it runs for still holds the window they are in, in its GUI
//! (`NEW_TILE_GUI_WINDOW`). The GUI builds its window once and every window built goes through `last_button`, so the
//! window the editor holds is either the one with these boxes or one without a row.

use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::OnceLock;

use crate::game::build::{
    NEW_TILE_GUI_WINDOW, NewTileSites, new_tile_window, tile_editor, tile_editor_state,
};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::maps::size_row::{
    self, CUSTOM_SIZE, Kept, Limits, MakeButtonFn, Refusal, Row, Sides, Window, widget_at,
};
use crate::log;
use crate::patch::call;

/// `void RequestNewTile(TileEditor*, const int (*size)[3])`: cells along x and y, and a third value the game sets
/// to 0.
type RequestFn = unsafe extern "C-unwind" fn(editor: *mut c_void, size: *const [i32; 3]);
/// The getter the click calls on the window's widget to find the second widget it hides.
type ShownWithFn = unsafe extern "C-unwind" fn(widget: *mut c_void) -> *mut c_void;

/// The longest side the row accepts; Play uses the same limit (`editor_play::tile`).
pub const MOST_CELLS: i32 = 64;
const NOTE: &CStr = c"Square sides 1 to 64";
const LIMITS: Limits = Limits {
    most: MOST_CELLS,
    default: 16,
};
static KEPT: Kept = Kept::new(Window {
    name: "tile builder: the New Tile window",
    widget: new_tile_window::WIDGET,
    buttons: new_tile_window::BUTTONS,
    limits: LIMITS,
    note: NOTE,
});

static HOOK: OnceLock<Hook> = OnceLock::new();

struct Hook {
    row: Row,
    request: RequestFn,
    shown_with: ShownWithFn,
}

/// Retargets the window's five button calls and the click's request call.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs that code yet
/// (`call::retarget`).
pub unsafe fn install(image: &Image, sites: &NewTileSites) -> Result<(), InstallError> {
    let address = |rva: u32| image.place(rva).ok_or(InstallError::OutsideImage);
    let make_button = address(sites.make_button.rva)?;
    let request = address(sites.request.rva)?;
    // SAFETY: the functions discovery matched against the reference bodies, with these signatures; likewise the
    // row's.
    let hook = unsafe {
        Hook {
            row: Row::at(image, &sites.row, sites.make_button.rva)
                .ok_or(InstallError::OutsideImage)?,
            request: std::mem::transmute::<usize, RequestFn>(request),
            shown_with: std::mem::transmute::<usize, ShownWithFn>(address(sites.shown_with.rva)?),
        }
    };
    let label_sites = sites
        .button_calls
        .iter()
        .map(|site| address(site.rva).map(|address| address as *mut u8))
        .collect::<Result<Vec<_>, _>>()?;
    let button_site = address(sites.last_button_call.rva)? as *mut u8;
    let click_site = address(sites.click_call.rva)? as *mut u8;
    HOOK.set(hook).map_err(|_| InstallError::AlreadyInstalled)?;
    let labelled: MakeButtonFn = labelled_button;
    let last: MakeButtonFn = last_button;
    let asked: RequestFn = request_tile;
    // SAFETY: the verified calls in the exe's code, which stays loaded; no thread runs them yet (the caller's
    // contract); each detour takes its callee's arguments and returns as it does. The request goes first, so a row
    // whose Create does nothing is never shown.
    unsafe { call::retarget(click_site, request, asked as usize) }
        .map_err(InstallError::at("the click's new-tile request call"))?;
    // SAFETY: as above.
    unsafe { call::retarget_all(&label_sites, make_button, labelled as usize) }
        .map_err(InstallError::at("the window's button calls"))?;
    // SAFETY: as above.
    unsafe { call::retarget(button_site, make_button, last as usize) }
        .map_err(InstallError::at("the window's button calls"))
}

fn installed() -> &'static Hook {
    // The detours are reached only through calls retargeted after HOOK was set.
    HOOK.get().unwrap_or_else(|| std::process::abort())
}

/// A button's label from its size, in the style of the New World buttons ("32 x 32").
fn label(size: i32) -> CString {
    CString::new(format!("{size} x {size}")).unwrap_or_default()
}

// # Safety
// Called through one of the window's first four retargeted calls, with the button maker's arguments, on the main
// thread.
unsafe extern "C-unwind" fn labelled_button(
    rows: *mut u8,
    _label: *const c_char,
    size: i32,
) -> *mut c_void {
    let label = label(size);
    // SAFETY: the caller's contract; the maker copies the label into the button's caption.
    unsafe { (installed().row.make_button)(rows, label.as_ptr(), size) }
}

// # Safety
// Called through the window's retargeted last call, with the button maker's arguments, on the main thread.
unsafe extern "C-unwind" fn last_button(
    rows: *mut u8,
    label: *const c_char,
    size: i32,
) -> *mut c_void {
    let hook = installed();
    // SAFETY: the caller's contract.
    let last = unsafe { labelled_button(rows, label, size) };
    // SAFETY: the maker's rows, live for the whole call that builds the window.
    unsafe { KEPT.made(&hook.row, rows) };
    last
}

/// The Tile Builder's frame for its New Tile window (`Kept::frame`).
///
/// # Safety
/// `state` is the live TileEditorState the loop asked for its next state, on the loop's thread, outside a click.
pub unsafe fn frame(state: *const u8) {
    // Runs on every Tile Builder frame, whether or not the window hook was installed.
    let Some(hook) = HOOK.get() else {
        return;
    };
    // SAFETY: the caller's contract; the editor's live window, if any: its MyGUI window and the second widget the
    // click hides with it, found the way the click finds it.
    unsafe {
        KEPT.frame(&hook.row, kept_window(state), |window| {
            let widget = widget_at(window, new_tile_window::WIDGET);
            if !widget.is_null() {
                size_row::show(widget);
                size_row::show((hook.shown_with)(widget));
            }
        });
    }
}

// The New Tile window held in the GUI of `state`'s TileEditor, or 0 while there is none.
//
// # Safety
// As for `frame`.
unsafe fn kept_window(state: *const u8) -> usize {
    // SAFETY: the caller's contract. The state holds its TileEditor, the editor its GUI and the GUI its window, each
    // pointer where the state's load, the save and the GUI build store it (their digests pin the offsets).
    unsafe {
        let editor = state
            .add(tile_editor_state::EDITOR)
            .cast::<*const u8>()
            .read();
        if editor.is_null() {
            return 0;
        }
        let gui = editor.add(tile_editor::GUI).cast::<*const u8>().read();
        if gui.is_null() {
            return 0;
        }
        gui.add(NEW_TILE_GUI_WINDOW).cast::<usize>().read()
    }
}

// # Safety
// Called through the click's retargeted call, with the request's arguments, on the main thread.
unsafe extern "C-unwind" fn request_tile(editor: *mut c_void, size: *const [i32; 3]) {
    let hook = installed();
    // SAFETY: the caller's contract; the click's triple.
    let asked = unsafe { size.read() };
    if asked[0] != CUSTOM_SIZE {
        // SAFETY: the caller's contract.
        return unsafe { (hook.request)(editor, size) };
    }
    // SAFETY: on the main thread, inside Create's click.
    let sides = unsafe { KEPT.create(&hook.row) };
    log::line(&line(sides));
    if sides.refusal().is_some() {
        return;
    }
    let triple = [sides.width.cells, sides.height.cells, asked[2]];
    // SAFETY: the game's request with its editor and a triple shaped like the click's. The click also passes a triple
    // on its own stack, and the "unsaved changes" prompt outlives the click, so the request must copy it rather than
    // keep the pointer.
    unsafe { (hook.request)(editor, &triple) };
}

/// The log line for a requested tile or a refused Create.
fn line(sides: Sides) -> String {
    let (width, height) = (sides.width.cells, sides.height.cells);
    let head = match sides.refusal() {
        Some(Refusal::Past(_)) => format!(
            "tile builder: no tile from the New Tile window, a side was past 1..{}; the boxes now hold {width} x \
             {height}",
            LIMITS.most
        ),
        Some(Refusal::Unequal) => format!(
            "tile builder: no tile from the New Tile window, its sides {width} x {height} differ and only a square \
             is made"
        ),
        None => format!("tile builder: a new {width} x {height} tile from the New Tile window"),
    };
    head + &sides.notes(LIMITS.most)
}

#[cfg(test)]
mod tests;
