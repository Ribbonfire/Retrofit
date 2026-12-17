//! Retrofit's row of side boxes in an editor's size window.
//!
//! After the game's last size button the window gets two text boxes, width and height, with an "x" between them, a
//! Create button made by the game's own button maker, and a note under it; the game's buttons stay as presets.
//! Create's click takes the game's path with a size no game button uses (`CUSTOM_SIZE`), which the window's own
//! detour reads as the two boxes' sides.
//!
//! Create makes only squares, like the game's own sizes: both boxes hold the same side, and whatever is typed in one
//! is copied to the other every frame and before Create reads them (`mirror`). A side outside the window's limits
//! makes nothing (its box is set to the nearer limit), nor would two different sides, and the note says why. The click
//! hides the window once its call returns, so the window is shown again from the editor's next frame (`show`).
//!
//! The button maker and every MyGUI call may throw a C++ exception ("C-unwind"), so none of them runs inside a
//! `catch_unwind`; the code between them does not panic.

mod kept;
mod mirror;
mod sides;

use std::ffi::{CStr, CString, c_char, c_void};

pub use self::kept::{Kept, widget_at};
use self::mirror::{Leader, Seen};
pub use self::sides::{Limits, Past, Refusal, Sides};
#[cfg(test)]
pub use self::sides::{Read, Side};
use crate::game::build::{
    ROW_ALIGN, ROW_HEIGHT, ROW_LEFT, ROW_STEP, ROW_TOP, ROW_WIDTH, SizeRowSites,
    TEXTBOX_SET_FONT_SLOT, TEXTBOX_SET_TEXT_ALIGN_SLOT, rows,
};
use crate::game::image::Image;
use crate::hooks::msvc::MsvcString;
use crate::hooks::mygui::{
    self, AlignFn, CaptionFn, ColourFn, MyGuiCalls, TextFn, TextLook, check_made,
};
use crate::log;

/// `Widget* MakeButton(Rows*, const char* label, int size)`, the same in both windows.
pub type MakeButtonFn =
    unsafe extern "C-unwind" fn(rows: *mut u8, label: *const c_char, size: i32) -> *mut c_void;
pub type GrowFn = unsafe extern "C-unwind" fn(
    buttons: *mut u8,
    at: *mut usize,
    value: *const usize,
) -> *mut usize;
pub type ClientFn = unsafe extern "C-unwind" fn(widget: *mut c_void) -> *mut c_void;

/// The size Create's click carries: no game button uses it, and the game itself would make nothing of it.
pub const CUSTOM_SIZE: i32 = i32::MIN;
/// A box is drawn like the World Builder's own text fields (the Tile Browser's search): a flat fill in the grey of the
/// window's buttons, with white text centred like the button labels. The fill is a plain widget under a borderless
/// EditBox; the editor's own "EditorEditBox" skin is the Tile Editor's white field, which does not match these
/// windows' buttons.
const FILL: &CStr = c"Widget";
const FILL_SKIN: &CStr = c"WhiteSkin";
/// The game's button grey, (95, 104, 108), sampled from the window's buttons and the Tile Browser's search field.
pub const FILL_COLOUR: [f32; 4] = [95.0 / 255.0, 104.0 / 255.0, 108.0 / 255.0, 1.0];
const EDIT_BOX: &CStr = c"EditBox";
/// MyGUI's EditBox with no background: white text over what lies under it.
const EDIT_BOX_SKIN: &CStr = c"EditBoxEmpty";
/// The window's caption font, also used by its button labels.
const FONT: &CStr = c"SM_LabelTiny";
/// MyGUI's `Align::Center`.
pub const CENTRE: u32 = 0;
const CREATE: &CStr = c"Create";
/// The "x" between the two boxes, as in the game's button labels ("32 x 32").
const SIGN: &CStr = c"x";
const SIGN_WIDTH: i32 = 24;
/// The "x": the window's caption font, white, centred.
const SIGN_LOOK: TextLook = TextLook {
    font: FONT,
    align: CENTRE,
    colour: [1.0, 1.0, 1.0, 1.0],
    shadow_colour: [0.0, 0.0, 0.0, 0.0],
};
/// The note is a hint, so grey rather than the labels' white. It is a step lighter than the toolbar's idle icons
/// (130, 130, 128): that grey would give small text 3.5:1 contrast on the window, this one gives 4.7:1.
const NOTE_LOOK: TextLook = TextLook {
    colour: [0.6, 0.6, 0.6, 1.0],
    ..SIGN_LOOK
};
pub const NOTE_COLOUR: [f32; 4] = NOTE_LOOK.colour;
/// The note after a refused Create uses the labels' white: it is a message to read, not a hint.
pub const PAST_COLOUR: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// The functions, from the exe and MyGUI, that build and read a row.
pub struct Row {
    pub make_button: MakeButtonFn,
    pub grow_buttons: GrowFn,
    pub client: ClientFn,
    pub caption: CaptionFn,
    pub edit_box_vtable: usize,
    pub widget_vtable: usize,
    pub set_colour: ColourFn,
    pub mygui: MyGuiCalls,
}

/// What differs between the windows.
pub struct Window {
    /// The window's name in the log, prefixed with its feature ("big maps: the New World window").
    pub name: &'static str,
    /// Offsets of the window object's MyGUI window and of its vector of buttons.
    pub widget: usize,
    pub buttons: usize,
    pub limits: Limits,
    /// The note under Create until a Create is refused.
    pub note: &'static CStr,
}

/// The widgets of a row, stored as integers so a static Mutex can hold them; only the main thread uses them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Boxes {
    pub width: usize,
    pub height: usize,
    /// The game's window object, and the note under Create (0 if MyGUI made none).
    pub window: usize,
    pub note: usize,
}

impl Row {
    /// The functions at the sites discovery found, with `make_button` as the window's button maker; `None` if one
    /// lies outside the image.
    ///
    /// # Safety
    /// `image` is the loaded exe in which discovery found `sites` and `make_button`, with these signatures.
    pub unsafe fn at(image: &Image, sites: &SizeRowSites, make_button: u32) -> Option<Self> {
        let address = |rva: u32| image.place(rva);
        // SAFETY: the functions discovery matched against the reference bodies, with these signatures; likewise
        // MyGUI's.
        unsafe {
            Some(Self {
                make_button: std::mem::transmute::<usize, MakeButtonFn>(address(make_button)?),
                grow_buttons: std::mem::transmute::<usize, GrowFn>(address(
                    sites.grow_buttons.rva,
                )?),
                client: std::mem::transmute::<usize, ClientFn>(address(sites.client.rva)?),
                caption: std::mem::transmute::<usize, CaptionFn>(address(sites.edit_caption.rva)?),
                edit_box_vtable: address(sites.edit_box_vtable_rva)?,
                widget_vtable: address(sites.widget_vtable_rva)?,
                set_colour: std::mem::transmute::<usize, ColourFn>(address(sites.set_colour.rva)?),
                mygui: MyGuiCalls::at(image, &sites.mygui)?,
            })
        }
    }

    /// Adds the row of side boxes, Create and the note below the last button.
    ///
    /// # Safety
    /// `rows` is the button maker's first argument, inside the constructor of the window `window` describes, on the
    /// main thread.
    unsafe fn add(&self, rows: *mut u8, window: &Window) -> Result<Boxes, String> {
        // SAFETY: the maker's rows hold pointers to the row count and to the window (offsets pinned by the maker's
        // digest).
        let (count, object) = unsafe {
            (
                rows.add(rows::COUNT).cast::<*mut i32>().read(),
                rows.add(rows::WINDOW).cast::<*mut u8>().read(),
            )
        };
        // SAFETY: the window under construction; its MyGUI window is made before its first button.
        let widget = unsafe { object.add(window.widget).cast::<*mut c_void>().read() };
        // SAFETY: the window's live MyGUI window.
        let client = unsafe { (self.client)(widget) };
        if client.is_null() {
            return Err("the window has no client".to_owned());
        }
        // SAFETY: the constructor's row count, alive for the whole constructor.
        let before = unsafe { count.read() };
        let mut made = Vec::with_capacity(5);
        // SAFETY: as above; `client` is live, on the main thread.
        let sides = unsafe { self.sides_row(client, next_row(count), window.limits, &mut made) };
        let (width, height) = match sides {
            Ok(sides) => sides,
            Err(why) => {
                // No Create without both boxes: hide whatever was made of the row and give its row back.
                for widget in made {
                    // SAFETY: a widget of ours just made in the live client.
                    unsafe { self.mygui.set_visible(widget, false) };
                }
                // SAFETY: as above.
                unsafe { count.write(before) };
                return Err(why);
            }
        };
        // SAFETY: the maker with its own rows, as the constructor calls it.
        let create = unsafe { (self.make_button)(rows, CREATE.as_ptr(), CUSTOM_SIZE) };
        // SAFETY: the window under construction, and the button its maker returned.
        unsafe { self.keep_button(object.add(window.buttons), create) };
        // SAFETY: as above.
        let top = unsafe { next_row(count) };
        // SAFETY: as above.
        let note = unsafe {
            self.mygui.make_text_box(
                client,
                &[ROW_LEFT, top, ROW_WIDTH, ROW_HEIGHT],
                ROW_ALIGN,
                c"",
                &NOTE_LOOK,
            )
        };
        let note = match note {
            Ok(note) => {
                // SAFETY: the TextBox just made.
                unsafe { self.mygui.write(note, window.note) };
                note as usize
            }
            Err(why) => {
                log::line(&format!("{} has no note under Create, {why}", window.name));
                0
            }
        };
        Ok(Boxes {
            width: width as usize,
            height: height as usize,
            window: object as usize,
            note,
        })
    }

    // The two boxes with the "x" between them at `top`; each widget is pushed to `made` as soon as it exists.
    //
    // # Safety
    // `client` is live, on the main thread.
    unsafe fn sides_row(
        &self,
        client: *mut c_void,
        top: i32,
        limits: Limits,
        made: &mut Vec<*mut c_void>,
    ) -> Result<(*mut c_void, *mut c_void), String> {
        let side = (ROW_WIDTH - SIGN_WIDTH) / 2;
        // SAFETY: the caller's contract.
        let width = unsafe { self.edit_box(client, [ROW_LEFT, top, side, ROW_HEIGHT], made) }?;
        // SAFETY: as above.
        let sign = unsafe {
            self.mygui.make_text_box(
                client,
                &[ROW_LEFT + side, top, SIGN_WIDTH, ROW_HEIGHT],
                ROW_ALIGN,
                c"",
                &SIGN_LOOK,
            )
        }?;
        made.push(sign);
        // SAFETY: the TextBox just made.
        unsafe { self.mygui.write(sign, SIGN) };
        // SAFETY: as above.
        let height = unsafe {
            self.edit_box(
                client,
                [ROW_LEFT + side + SIGN_WIDTH, top, side, ROW_HEIGHT],
                made,
            )
        }?;
        let default = Sides::text(limits.default);
        // SAFETY: the EditBoxes just made, whose setCaption copies the text.
        unsafe {
            self.mygui.write(width, &default);
            self.mygui.write(height, &default);
        }
        Ok((width, height))
    }

    // A box at `coord`: its grey fill, then the EditBox over it in the window's font, centred. Each widget is pushed
    // to `made` as soon as it exists.
    //
    // # Safety
    // `parent` is live, on the main thread.
    unsafe fn edit_box(
        &self,
        parent: *mut c_void,
        coord: [i32; 4],
        made: &mut Vec<*mut c_void>,
    ) -> Result<*mut c_void, String> {
        // SAFETY: the caller's contract.
        let fill = unsafe {
            self.mygui
                .create(parent, FILL, FILL_SKIN, &coord, ROW_ALIGN, c"")
        };
        if !fill.is_null() {
            made.push(fill);
        }
        // SAFETY: the widget createWidgetT returned, if any.
        unsafe { check_made(fill, self.widget_vtable, "Widget") }?;
        // SAFETY: the Widget just made. It ignores keyboard and mouse so clicks reach the box; setColour copies the
        // colour.
        unsafe {
            self.mygui.ignore_input(fill);
            (self.set_colour)(fill, &FILL_COLOUR);
        }
        // SAFETY: the caller's contract; made after the fill, so it is drawn over it.
        let edit_box = unsafe {
            self.mygui
                .create(parent, EDIT_BOX, EDIT_BOX_SKIN, &coord, ROW_ALIGN, c"")
        };
        if !edit_box.is_null() {
            // Whatever MyGUI returned, EditBox or not, is hidden with the rest of a row that fails.
            made.push(edit_box);
        }
        // SAFETY: the widget createWidgetT returned, if any.
        unsafe { check_made(edit_box, self.edit_box_vtable, "EditBox") }?;
        let font = MsvcString::over(FONT);
        // SAFETY: the EditBox just made. EditBox derives from TextBox, so its own setFontName and setTextAlign (which
        // apply to its text) sit in the vtable slots TextBox declares; each copies its argument.
        unsafe {
            let slots = self.edit_box_vtable as *const usize;
            let set_font = std::mem::transmute::<usize, TextFn>(
                slots.add(TEXTBOX_SET_FONT_SLOT as usize).read(),
            );
            let set_text_align = std::mem::transmute::<usize, AlignFn>(
                slots.add(TEXTBOX_SET_TEXT_ALIGN_SLOT as usize).read(),
            );
            set_font(edit_box, &font);
            set_text_align(edit_box, CENTRE);
        }
        Ok(edit_box)
    }

    // Pushes `button` into the window's vector of buttons at `buttons`, as the constructor pushes its own.
    //
    // # Safety
    // `buttons` is the vector of the window under construction, `button` a button its maker returned; on the main
    // thread.
    unsafe fn keep_button(&self, buttons: *mut u8, button: *mut c_void) {
        // SAFETY: the window's vector is three pointers, its layout pinned by the constructor's digest.
        unsafe {
            let end = buttons.add(8).cast::<*mut usize>();
            let room = buttons.add(16).cast::<*mut usize>().read();
            let at = end.read();
            let value = button as usize;
            if at == room {
                (self.grow_buttons)(buttons, at, &value);
            } else {
                at.write(value);
                end.write(at.add(1));
            }
        }
    }

    /// Reads the sides in the row's boxes. Whatever was typed since `seen` is first copied to both (`mirror`); the
    /// sides are written back as read and recorded in `seen`. A box that is not ours or holds no number gives the
    /// window's default.
    ///
    /// # Safety
    /// On the main thread, while the boxes' window lives.
    unsafe fn sides(&self, boxes: Boxes, limits: Limits, seen: &mut Seen) -> Sides {
        // SAFETY: the caller's contract.
        unsafe { self.mirror(boxes, seen) };
        // SAFETY: as above.
        let sides = unsafe { self.write_back(boxes, limits) };
        // SAFETY: as above. The boxes now agree unless one was unreadable and got the default, in which case this
        // copies the width into it; either way it records what they hold for the next frame.
        unsafe { self.mirror(boxes, seen) };
        sides
    }

    // Reads the sides in the boxes and writes them back as read.
    //
    // # Safety
    // As for `sides`.
    unsafe fn write_back(&self, boxes: Boxes, limits: Limits) -> Sides {
        let mut sides = Sides::both(limits.default_side());
        for (side, edit_box) in [
            (&mut sides.width, boxes.width),
            (&mut sides.height, boxes.height),
        ] {
            let edit_box = edit_box as *mut c_void;
            // SAFETY: a live EditBox of ours; its vtable is read only to guard against a mistake in that.
            if unsafe { check_made(edit_box, self.edit_box_vtable, "EditBox") }.is_err() {
                continue;
            }
            // SAFETY: a live EditBox of ours; getCaption returns its UString, read before anything else runs.
            *side = unsafe { sides::read(self.caption, edit_box, limits) };
            // SAFETY: as above; setCaption copies the text.
            unsafe { self.mygui.write(edit_box, &Sides::text(side.cells)) };
        }
        sides
    }

    /// Copies the box typed in since `seen` to the other, so both hold the same text, and records it in `seen`. A box
    /// that is not ours, or whose text `sides` cannot read, leaves both unchanged.
    ///
    /// # Safety
    /// On the main thread, while the boxes' window lives.
    unsafe fn mirror(&self, boxes: Boxes, seen: &mut Seen) {
        // SAFETY: the caller's contract.
        let typed = |edit_box: usize| unsafe { self.typed(edit_box as *mut c_void) };
        let (Some(width), Some(height)) = (typed(boxes.width), typed(boxes.height)) else {
            return;
        };
        let (text, follower) = match mirror::leader(seen, &width, &height) {
            None => {
                *seen = Seen { width, height };
                return;
            }
            Some(Leader::Width) => (width, boxes.height),
            Some(Leader::Height) => (height, boxes.width),
        };
        if let Ok(caption) = CString::new(String::from_utf16_lossy(&text)) {
            // SAFETY: a live EditBox of ours (`typed` checked it); setCaption copies the text.
            unsafe { self.mygui.write(follower as *mut c_void, &caption) };
        }
        *seen = Seen::both(text);
    }

    // The text of `edit_box`, if it is ours.
    //
    // # Safety
    // `edit_box` is a live widget of the row, on the main thread.
    unsafe fn typed(&self, edit_box: *mut c_void) -> Option<Vec<u16>> {
        // SAFETY: the caller's contract; the vtable is read only to guard against a mistake in that.
        unsafe { check_made(edit_box, self.edit_box_vtable, "EditBox") }.ok()?;
        // SAFETY: a live EditBox of ours.
        unsafe { sides::typed(self.caption, edit_box) }
    }

    /// Writes `text` in `colour` into the note under Create, if the row has one.
    ///
    /// # Safety
    /// On the main thread, while the note's window lives.
    unsafe fn say(&self, boxes: Boxes, text: &CStr, colour: &[f32; 4]) {
        let note = boxes.note as *mut c_void;
        if note.is_null() {
            return;
        }
        // SAFETY: the live TextBox of ours under Create; both copy their argument.
        unsafe {
            self.mygui.write(note, text);
            (self.mygui.set_colour)(note, colour);
        }
    }
}

/// The note after a refused Create: for a side outside the limits, whose box now holds the nearer limit, or for two
/// different sides.
pub fn refusal_note(refusal: Refusal, limits: Limits) -> CString {
    let text = match refusal {
        Refusal::Past(Past::Most) => format!(
            "A side is {} at most;\nthe box now holds {}",
            limits.most, limits.most
        ),
        Refusal::Past(Past::Least) => "A side is 1 at least;\nthe box now holds 1".to_owned(),
        Refusal::Unequal => "Sides must be equal;\nonly squares are made".to_owned(),
    };
    CString::new(text).unwrap_or_default()
}

/// Shows `widget` again after a click hid it, as the game's own click-and-show does.
///
/// # Safety
/// As for `mygui::set_visible`.
pub unsafe fn show(widget: *mut c_void) {
    // SAFETY: the caller's contract.
    unsafe { mygui::set_visible(widget, true) };
}

// Adds a row to the window, as the button maker does, and returns its top.
//
// # Safety
// `count` is the constructor's row count, which the maker reads and writes the same way.
unsafe fn next_row(count: *mut i32) -> i32 {
    // SAFETY: the caller's contract.
    let row = unsafe {
        let row = count.read();
        count.write(row + 1);
        row
    };
    ROW_TOP + row * ROW_STEP
}

#[cfg(test)]
pub mod fakes;
