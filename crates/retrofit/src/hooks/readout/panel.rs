//! Detailed's strips as MyGUI widgets.
//!
//! A backing in the game's large HUD skin sits under the root and holds a plain white widget for every bar, dot and
//! line; each gets its place, colour and alpha at every reading (`strips`). MyGUI draws later widgets over earlier
//! ones, so the backing is made before the box, together with it, and stays hidden until Detailed shows. Bars and dots
//! are made before the lines so the lines draw on top.

use std::collections::VecDeque;
use std::ffi::{CStr, c_void};
use std::ptr;

use super::meter::{Reading, SPAN_WINDOWS};
use super::strips::{self, Look};
use super::widget::{ANCHOR, StripCalls};
use crate::hooks::mygui::{MyGuiCalls, check_made};

/// The backing's name under the root.
const BACKING_NAME: &CStr = c"Retrofit.PerformanceReadout.Strips";
const WIDGET: &CStr = c"Widget";
/// The game's large HUD backing, the one behind the health bar: a blurred nine-slice panel whose corners keep their
/// size at any height (`Gui/Resolutions/*/BlurrySkin.xml`). The small one is three slices sized for a 20 px bar, and
/// its rounded ends stretch into slanted arcs at other heights.
const BACKING_SKIN: &CStr = c"HudBackgroundLarge";
/// A plain white texel; the game's own layouts draw their lines with it.
const PLAIN_SKIN: &CStr = c"WhiteSkin";
const NOWHERE: [i32; 4] = [0; 4];

/// The strip widgets under one of the HUD's roots.
#[derive(Debug)]
pub struct Panel {
    backing: *mut c_void,
    bars: [*mut c_void; SPAN_WINDOWS],
    dots: [*mut c_void; SPAN_WINDOWS],
    hairlines: [*mut c_void; 3],
    /// Whether the backing was last shown.
    shown: bool,
}

// SAFETY: the widgets are handed to MyGUI only on the game's main thread, from its GUI step; the readout's state sits
// behind a lock only so it can live in a static.
unsafe impl Send for Panel {}

impl StripCalls {
    /// Makes the strip widgets under `root`, with the backing hidden; an error if MyGUI made something other than a
    /// Widget.
    ///
    /// # Safety
    /// `root` is a live MyGUI widget; on the main thread, from the game's GUI step.
    pub unsafe fn make_panel(
        &self,
        mygui: &MyGuiCalls,
        root: *mut c_void,
    ) -> Result<Panel, String> {
        // SAFETY: the caller's contract, and each widget made here is checked live before it is used.
        unsafe {
            let backing = mygui.create(root, WIDGET, BACKING_SKIN, &NOWHERE, ANCHOR, BACKING_NAME);
            check_made(backing, self.widget_vtable, "Widget")?;
            mygui.ignore_input(backing);
            mygui.set_visible(backing, false);
            let plain = || {
                let widget = mygui.create(backing, WIDGET, PLAIN_SKIN, &NOWHERE, ANCHOR, c"");
                check_made(widget, self.widget_vtable, "Widget")?;
                mygui.ignore_input(widget);
                Ok::<_, String>(widget)
            };
            let mut panel = Panel {
                backing,
                bars: [ptr::null_mut(); SPAN_WINDOWS],
                dots: [ptr::null_mut(); SPAN_WINDOWS],
                hairlines: [ptr::null_mut(); 3],
                shown: false,
            };
            for widget in panel.bars.iter_mut().chain(&mut panel.dots) {
                *widget = plain()?;
            }
            for widget in &mut panel.hairlines {
                *widget = plain()?;
            }
            Ok(panel)
        }
    }

    /// Draws `recent` in `panel` below the text of `text_box`, which holds `line_count` lines, and shows the panel.
    /// Hides it while the text has no size.
    ///
    /// # Safety
    /// `panel` is under the live root of this frame (`Panel::is_under`) and `text_box` is the readout's live box there;
    /// on the main thread.
    pub unsafe fn draw_panel(
        &self,
        mygui: &MyGuiCalls,
        panel: &mut Panel,
        text_box: *mut c_void,
        line_count: usize,
        recent: &VecDeque<Reading>,
    ) {
        let mut size = [0; 2];
        // SAFETY: the caller's contract; getTextSize writes the size to the pointer it is given.
        unsafe { (self.text_size)(text_box, &mut size) };
        let Some(layout) = strips::layout(size, line_count, recent) else {
            // SAFETY: the caller's contract.
            return unsafe { panel.hide(mygui) };
        };
        let looks = layout
            .bars
            .iter()
            .chain(&layout.dots)
            .chain(&layout.hairlines);
        let widgets = panel.bars.iter().chain(&panel.dots).chain(&panel.hairlines);
        // SAFETY: the caller's contract: the backing and its own widgets are live.
        unsafe {
            place(self, panel.backing, &layout.backing);
            for (&widget, look) in widgets.zip(looks) {
                paint(self, widget, look);
            }
            if !panel.shown {
                mygui.set_visible(panel.backing, true);
                panel.shown = true;
            }
        }
    }
}

impl Panel {
    /// Whether this panel is the one under `root`, i.e. the backing with its name there is this one.
    ///
    /// # Safety
    /// `root` is a live MyGUI widget; on the main thread, from the game's GUI step.
    pub unsafe fn is_under(&self, mygui: &MyGuiCalls, root: *mut c_void) -> bool {
        // SAFETY: the caller's contract.
        unsafe { mygui.find_named(root, BACKING_NAME) == self.backing }
    }

    /// Hides the panel if it is shown.
    ///
    /// # Safety
    /// The panel is under the live root of this frame (`is_under`); on the main thread.
    pub unsafe fn hide(&mut self, mygui: &MyGuiCalls) {
        if self.shown {
            // SAFETY: the caller's contract.
            unsafe { mygui.set_visible(self.backing, false) };
            self.shown = false;
        }
    }
}

/// # Safety
/// `widget` is a live MyGUI widget; on the main thread.
unsafe fn place(strips: &StripCalls, widget: *mut c_void, &[left, top, width, height]: &[i32; 4]) {
    // SAFETY: the caller's contract.
    unsafe { (strips.set_coord)(widget, left, top, width, height) };
}

/// Places `widget` at `look`'s coordinates in its colour. MyGUI skins take a colour's red, green and blue but keep
/// their own alpha, so alpha is set separately.
///
/// # Safety
/// As for `place`.
unsafe fn paint(strips: &StripCalls, widget: *mut c_void, look: &Look) {
    // SAFETY: the caller's contract; setColour copies the colour.
    unsafe {
        place(strips, widget, &look.coord);
        (strips.set_colour)(widget, &look.colour);
        (strips.set_alpha)(widget, look.colour[3]);
    }
}
