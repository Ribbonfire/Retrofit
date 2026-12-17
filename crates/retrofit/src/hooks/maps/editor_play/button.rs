//! The Play button. In the World Builder's GUI build, Redo's add call goes through `add_then_play`; in the Tile
//! Builder's, the clutter tool's add call goes through `add_then_tile_play` (both editors fill the same toolbar type
//! through the same add function). Each detour makes the game's add and then adds Play the way the World Builder adds
//! Share World: an icon matching the toolbar's set (`icon`), tinted the way Share World's is, and a tooltip like the
//! editors' own (both toolbars are English only).

use std::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;

use super::icon::Icon;
use super::{off, start, tile};
use crate::game::build::EditorPlaySites;
use crate::game::build::editor_play::{ITEM_TINT, ITEM_TOOLTIP};
use crate::hooks::InstallError;
use crate::hooks::msvc::{MsvcString, PlainFunction};
use crate::log;
use crate::patch::call;

const NAME: &CStr = c"Play";
/// Green, the usual colour of a play button, distinct from the toolbar's other hues (Undo's yellow, Share's lilac,
/// Exit's red) and from the mint of a selected tool.
const TINT: [f32; 4] = [0.38, 0.86, 0.36, 1.0];

/// One editor's Play: what its click runs, and its tooltip.
struct Play {
    click: fn(),
    tooltip: &'static CStr,
}

const WORLD: Play = Play {
    click: start::request,
    tooltip: c"Save the world and play it from the camera",
};
const TILE: Play = Play {
    click: tile::request,
    tooltip: c"Save the tile and play it",
};

type AddItemFn =
    unsafe extern "C-unwind" fn(toolbar: *mut c_void, item: *mut c_void) -> *mut c_void;
type AddButtonFn = unsafe extern "C-unwind" fn(
    toolbar: *mut c_void,
    name: *const MsvcString,
    icon: *const MsvcString,
    on_click: *const PlainFunction,
    enabled: u8,
) -> *mut u8;
type AssignFn = unsafe extern "C-unwind" fn(string: *mut u8, text: *const c_char) -> *mut u8;

pub struct Toolbar {
    add_item: AddItemFn,
    add_button: AddButtonFn,
    assign: AssignFn,
    /// Where the icon is loaded from.
    icon: Icon,
}

impl Toolbar {
    /// # Safety
    /// The sites are the ones discovery found in the loaded exe, and the functions there have these signatures.
    pub unsafe fn at(
        sites: &EditorPlaySites,
        address: impl Fn(u32) -> Result<usize, InstallError>,
        icon: Icon,
    ) -> Result<Self, InstallError> {
        // SAFETY: the caller's contract.
        unsafe {
            Ok(Self {
                add_item: std::mem::transmute::<usize, AddItemFn>(address(sites.toolbar_add.rva)?),
                add_button: std::mem::transmute::<usize, AddButtonFn>(address(
                    sites.toolbar_button.rva,
                )?),
                assign: std::mem::transmute::<usize, AssignFn>(address(sites.string_assign.rva)?),
                icon,
            })
        }
    }
}

static TOOLBAR: OnceLock<Toolbar> = OnceLock::new();

/// Points Redo's add call at `add_then_play`.
///
/// # Safety
/// `site` is the verified call in the loaded exe's code, which no thread runs yet (`call::retarget`).
pub unsafe fn install(site: usize, toolbar: Toolbar) -> Result<(), InstallError> {
    let add_item = toolbar.add_item as usize;
    if TOOLBAR.set(toolbar).is_err() {
        return Err(InstallError::AlreadyInstalled);
    }
    let detour: AddItemFn = add_then_play;
    // SAFETY: the caller's contract; the detour takes the add's arguments and returns its result.
    unsafe { call::retarget(site as *mut u8, add_item, detour as usize) }
        .map_err(InstallError::at("Redo's add call"))
}

/// Points the Tile Builder's last add call at `add_then_tile_play`. Needs the toolbar functions `install` stored.
///
/// # Safety
/// As for `install`, for the Tile Builder's verified call to the same add.
pub unsafe fn install_tile(site: usize) -> Result<(), InstallError> {
    let toolbar = TOOLBAR.get().ok_or(InstallError::Shape(
        "the world editor's Play is not in, whose toolbar it takes",
    ))?;
    let detour: AddItemFn = add_then_tile_play;
    // SAFETY: the caller's contract; the detour takes the add's arguments and returns its result.
    unsafe { call::retarget(site as *mut u8, toolbar.add_item as usize, detour as usize) }
        .map_err(InstallError::at("the Tile Builder's last add call"))
}

// # Safety
// Called through the retargeted call in the World Builder's GUI build, with the add's arguments.
unsafe extern "C-unwind" fn add_then_play(toolbar: *mut c_void, item: *mut c_void) -> *mut c_void {
    // SAFETY: the caller's contract.
    unsafe { add_then(toolbar, item, &WORLD, off()) }
}

// # Safety
// Called through the retargeted call in the Tile Builder's GUI build, with the add's arguments.
unsafe extern "C-unwind" fn add_then_tile_play(
    toolbar: *mut c_void,
    item: *mut c_void,
) -> *mut c_void {
    // SAFETY: the caller's contract.
    unsafe { add_then(toolbar, item, &TILE, off()) }
}

// Runs the game's add, then adds Play unless `skip`.
//
// # Safety
// The add's arguments, in an editor's GUI build.
unsafe fn add_then(
    toolbar: *mut c_void,
    item: *mut c_void,
    play: &Play,
    skip: bool,
) -> *mut c_void {
    // The detours are reached only through calls retargeted after TOOLBAR was set.
    let Some(calls) = TOOLBAR.get() else {
        std::process::abort()
    };
    // SAFETY: the caller's contract.
    let added = unsafe { (calls.add_item)(toolbar, item) };
    if !skip {
        // SAFETY: the toolbar the build is filling, on its thread.
        unsafe { calls.add_play(toolbar, play) };
    }
    added
}

impl Toolbar {
    // # Safety
    // `toolbar` is the one an editor's GUI build is filling.
    unsafe fn add_play(&self, toolbar: *mut c_void, play: &Play) {
        let name = MsvcString::over(NAME);
        // SAFETY: the editor's GUI build, on the main thread (the caller's contract).
        let icon = MsvcString::over(unsafe { self.icon.path() });
        PlainFunction::with(play.click, |on_click| {
            // SAFETY: called as the build calls it for Share World; it copies the strings and the function.
            let button = unsafe { (self.add_button)(toolbar, &name, &icon, on_click, 1) };
            if button.is_null() {
                log::line("editor play: the toolbar made no Play button");
                return;
            }
            // SAFETY: the new item's tooltip is the std::string the build assigns Share World's tooltip to, and its
            // tint the four floats the build copies Share World's colour into (the build's digest pins both).
            unsafe {
                (self.assign)(button.add(ITEM_TOOLTIP), play.tooltip.as_ptr());
                button
                    .add(ITEM_TINT)
                    .cast::<[f32; 4]>()
                    .write_unaligned(TINT);
            }
        });
    }
}
