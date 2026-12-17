//! The readout's TextBox, found under the HUD's root by name or made there to look like the game's own HUD text,
//! through the exe's MyGUI (`hooks::mygui`). Also the functions Detailed's strips are drawn with.

use std::ffi::{CStr, c_void};
use std::mem;

use crate::game::build::StripSites;
use crate::game::image::Image;
use crate::hooks::mygui::{AlphaFn, ColourFn, CoordFn, MyGuiCalls, TextLook};

/// The widget's name under the root, used to find it again in later frames.
pub(super) const NAME: &CStr = c"Retrofit.PerformanceReadout";
/// Where the box's text starts under the root, in pixels; the root covers the whole view.
pub(super) const TEXT_AT: [i32; 2] = [16, 12];
/// The box's place under the root: x, y, width, height. The box draws only its text, and MyGUI clips text at the box's
/// edges, so it is sized for Detailed's lines with the font at any resolution.
const COORD: [i32; 4] = [TEXT_AT[0], TEXT_AT[1], 1600, 400];
/// MyGUI's `Align::Left | Align::Top`: the widget stays at its parent's top left when the view resizes.
pub(super) const ANCHOR: u32 = 2 | 8;
/// The font of the game's HUD text lines (HudGui2's build sets it on its HyperTextLines), text anchored at the box's
/// top left, in white with the shadow of the game's alert line layout (`TextShadowColour 0 0 0 0.4`).
const LOOK: TextLook = TextLook {
    font: c"X_Hud_PlayerName",
    align: 2 | 8,
    colour: [1.0, 1.0, 1.0, 1.0],
    shadow_colour: [0.0, 0.0, 0.0, 0.4],
};

/// MSVC returns a member function's struct through a pointer the caller passes after `this`.
pub(super) type TextSizeFn =
    unsafe extern "C-unwind" fn(text_box: *mut c_void, size: *mut [i32; 2]) -> *mut [i32; 2];

/// The MyGUI functions found in `StripSites`.
pub struct StripCalls {
    pub(super) widget_vtable: usize,
    pub(super) set_colour: ColourFn,
    pub(super) set_alpha: AlphaFn,
    pub(super) set_coord: CoordFn,
    pub(super) text_size: TextSizeFn,
}

impl StripCalls {
    /// The functions at `sites`, or `None` if any lies outside `image`; Detailed then shows its lines without strips.
    ///
    /// # Safety
    /// `image` is the loaded exe in which discovery found `sites`.
    pub unsafe fn at(image: &Image, sites: &StripSites) -> Option<Self> {
        let address = |rva: u32| image.place(rva);
        // SAFETY: MyGUI's functions, which discovery found by their reference bodies, have these types.
        unsafe {
            Some(Self {
                widget_vtable: address(sites.widget_vtable_rva)?,
                set_colour: mem::transmute::<usize, ColourFn>(address(sites.set_colour.rva)?),
                set_alpha: mem::transmute::<usize, AlphaFn>(address(sites.set_alpha.rva)?),
                set_coord: mem::transmute::<usize, CoordFn>(address(sites.set_coord.rva)?),
                text_size: mem::transmute::<usize, TextSizeFn>(address(sites.text_size.rva)?),
            })
        }
    }
}

/// The readout's box under `root`, if it was made there; an error if the widget with its name is not a TextBox.
///
/// # Safety
/// `root` is a live MyGUI widget; on the main thread, from the game's GUI step.
pub(super) unsafe fn find(
    mygui: &MyGuiCalls,
    root: *mut c_void,
) -> Result<Option<*mut c_void>, String> {
    // SAFETY: the caller's contract.
    unsafe { mygui.find_text_box(root, NAME) }
}

/// Makes the readout's box under `root` in the game's look; an error if MyGUI made something else.
///
/// # Safety
/// As for `find`.
pub(super) unsafe fn make(mygui: &MyGuiCalls, root: *mut c_void) -> Result<*mut c_void, String> {
    // SAFETY: the caller's contract.
    unsafe { mygui.make_text_box(root, &COORD, ANCHOR, NAME, &LOOK) }
}
