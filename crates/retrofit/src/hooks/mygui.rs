//! Calls into the game's statically linked MyGUI 3.4.2 at the addresses discovery found (`build::MyGuiSites`).
//! Retrofit finds, creates and writes its HUD, menu and options widgets through these.
//!
//! The function types are "C-unwind" because MyGUI reports some errors by throwing a C++ exception, which then
//! unwinds through Retrofit's frames back into the game just as it would through the game's own. For the same reason
//! these calls are never made inside `catch_unwind`: a foreign exception reaching it aborts the process.

pub mod clicks;
pub mod ustring;

use std::ffi::{CStr, c_void};
use std::mem;

use crate::game::build::{
    MyGuiSites, SKIN_ITEM_TEXTURE_NAME, WIDGET_INPUT_OFFSET, WIDGET_SET_VISIBLE_SLOT,
    WIDGET_SKIN_ITEM,
};
use crate::game::image::Image;
use crate::hooks::msvc::MsvcString;

/// Both the MyGUI widget type and the skin name of the plain text box used by the game's own layouts.
const TEXT_BOX: &CStr = c"TextBox";

pub type FindFn =
    unsafe extern "C-unwind" fn(widget: *mut c_void, name: *const MsvcString) -> *mut c_void;
pub type CreateFn = unsafe extern "C-unwind" fn(
    parent: *mut c_void,
    kind: *const MsvcString,
    skin: *const MsvcString,
    coord: *const [i32; 4],
    align: u32,
    name: *const MsvcString,
) -> *mut c_void;
/// `Widget::baseCreateWidget(this, style, type, skin, coord, align, layer, name, template)`, the function
/// `createWidgetT` calls. Unlike it, this one takes the `WidgetStyle` (an int) and the name of a layer.
pub type BaseCreateFn = unsafe extern "C-unwind" fn(
    parent: *mut c_void,
    style: i32,
    kind: *const MsvcString,
    skin: *const MsvcString,
    coord: *const [i32; 4],
    align: u32,
    layer: *const MsvcString,
    name: *const MsvcString,
    template: bool,
) -> *mut c_void;
pub type TextFn = unsafe extern "C-unwind" fn(widget: *mut c_void, text: *const MsvcString);
pub type FlagFn = unsafe extern "C-unwind" fn(widget: *mut c_void, on: bool);
/// `texture_utility::getTextureSize(name, cache)`. Loads the texture into MyGUI first if it is not loaded yet.
pub type TextureSizeFn =
    unsafe extern "C-unwind" fn(texture: *const MsvcString, cache: bool) -> *const [i32; 2];

/// Shows or hides one of the game's widgets through its virtual `setVisible`, which `Window` overrides. A null widget
/// is ignored.
///
/// # Safety
/// `widget` is a live MyGUI widget or null. Call on the main thread, and not while handling a click on that widget.
pub unsafe fn set_visible(widget: *mut c_void, visible: bool) {
    if widget.is_null() {
        return;
    }
    // SAFETY: the caller guarantees a live widget, and a widget's first pointer is its vtable.
    unsafe {
        let slots = widget.cast::<*const usize>().read();
        let set_visible =
            mem::transmute::<usize, FlagFn>(slots.add(WIDGET_SET_VISIBLE_SLOT as usize).read());
        set_visible(widget, visible);
    }
}

/// Returns the name of the texture that `widget`'s skin draws with.
///
/// # Safety
/// `widget` is a live MyGUI widget. Call on the main thread.
pub unsafe fn skin_texture_name(widget: *mut c_void) -> Vec<u8> {
    // SAFETY: the caller guarantees a live widget. The field is the SkinItem's texture name, a std::string (its
    // layout is read from `_setTextureName`), and it is copied out before a skin swap can change it.
    unsafe {
        (*widget
            .byte_add(WIDGET_SKIN_ITEM + SKIN_ITEM_TEXTURE_NAME)
            .cast::<MsvcString>())
        .bytes()
        .to_vec()
    }
}

pub type AlignFn = unsafe extern "C-unwind" fn(widget: *mut c_void, align: u32);
pub type ColourFn = unsafe extern "C-unwind" fn(widget: *mut c_void, colour: *const [f32; 4]);
pub type AlphaFn = unsafe extern "C-unwind" fn(widget: *mut c_void, alpha: f32);
/// `EditBox::getCaption(this)`. Returns a pointer to the box's own UString (see `ustring`).
pub type CaptionFn = unsafe extern "C-unwind" fn(edit_box: *mut c_void) -> *const u8;
pub type CoordFn =
    unsafe extern "C-unwind" fn(widget: *mut c_void, left: i32, top: i32, width: i32, height: i32);

/// The appearance of a Retrofit TextBox: one of the game's fonts, the text alignment, and the text and shadow colours.
#[derive(Debug)]
pub struct TextLook {
    pub font: &'static CStr,
    pub align: u32,
    pub colour: [f32; 4],
    pub shadow_colour: [f32; 4],
}

/// The MyGUI functions used to find, create and write Retrofit's text boxes, resolved in the loaded exe.
pub struct MyGuiCalls {
    pub(super) find: FindFn,
    pub(super) create: CreateFn,
    pub(super) need_key_focus: FlagFn,
    pub(super) need_mouse_focus: FlagFn,
    pub(super) caption: TextFn,
    pub(super) textbox_vtable: usize,
    /// `Widget::setVisible`; TextBox does not override it.
    pub(super) set_visible: FlagFn,
    pub(super) set_font: TextFn,
    pub(super) set_text_align: AlignFn,
    pub(super) set_colour: ColourFn,
    pub(super) set_shadow_colour: ColourFn,
    pub(super) set_shadow: FlagFn,
}

impl MyGuiCalls {
    /// Resolves the functions at `sites`. Returns `None` if any of them lies outside `image`.
    ///
    /// # Safety
    /// `image` is the loaded exe in which discovery found `sites`.
    pub unsafe fn at(image: &Image, sites: &MyGuiSites) -> Option<Self> {
        let address = |rva: u32| image.place(rva);
        // SAFETY: discovery matched each site against the reference MyGUI function of the type it is cast to here.
        unsafe {
            Some(Self {
                find: mem::transmute::<usize, FindFn>(address(sites.find_widget.rva)?),
                create: mem::transmute::<usize, CreateFn>(address(sites.create_widget.rva)?),
                need_key_focus: mem::transmute::<usize, FlagFn>(address(sites.need_key_focus.rva)?),
                need_mouse_focus: mem::transmute::<usize, FlagFn>(address(
                    sites.need_mouse_focus.rva,
                )?),
                caption: mem::transmute::<usize, TextFn>(address(sites.caption.rva)?),
                textbox_vtable: address(sites.textbox_vtable_rva)?,
                set_visible: mem::transmute::<usize, FlagFn>(address(sites.set_visible.rva)?),
                set_font: mem::transmute::<usize, TextFn>(address(sites.set_font.rva)?),
                set_text_align: mem::transmute::<usize, AlignFn>(address(
                    sites.set_text_align.rva,
                )?),
                set_colour: mem::transmute::<usize, ColourFn>(address(sites.set_colour.rva)?),
                set_shadow_colour: mem::transmute::<usize, ColourFn>(address(
                    sites.set_shadow_colour.rva,
                )?),
                set_shadow: mem::transmute::<usize, FlagFn>(address(sites.set_shadow.rva)?),
            })
        }
    }

    /// Finds the TextBox named `name` under `parent`. Fails if the widget of that name is of another class.
    ///
    /// # Safety
    /// `parent` is a live MyGUI widget. Call on the main thread.
    pub unsafe fn find_text_box(
        &self,
        parent: *mut c_void,
        name: &CStr,
    ) -> Result<Option<*mut c_void>, String> {
        // SAFETY: the caller's contract.
        let widget = unsafe { self.find_named(parent, name) };
        if widget.is_null() {
            return Ok(None);
        }
        // SAFETY: a non-null result of findWidget is a live widget.
        unsafe { check_class(widget, self.textbox_vtable, "TextBox", name) }?;
        Ok(Some(widget))
    }

    /// Creates a TextBox named `name` under `parent` at `coord`, anchored by `anchor` and styled by `look`, that never
    /// takes keyboard or mouse focus. Fails if MyGUI creates no widget or one of another class.
    ///
    /// # Safety
    /// As `find_text_box`.
    pub unsafe fn make_text_box(
        &self,
        parent: *mut c_void,
        coord: &[i32; 4],
        anchor: u32,
        name: &CStr,
        look: &TextLook,
    ) -> Result<*mut c_void, String> {
        // SAFETY: the caller's contract.
        let widget = unsafe { self.create(parent, TEXT_BOX, TEXT_BOX, coord, anchor, name) };
        // SAFETY: the result of createWidgetT, null or a live widget.
        unsafe { check_made(widget, self.textbox_vtable, "TextBox") }?;
        // SAFETY: `widget` is a live TextBox, the setters have the types of discovery's reference functions, and each
        // copies its argument.
        unsafe {
            self.set_text_look(widget, look.font, look.align);
            (self.set_colour)(widget, &look.colour);
            (self.set_shadow_colour)(widget, &look.shadow_colour);
            (self.set_shadow)(widget, true);
            self.ignore_input(widget);
        }
        Ok(widget)
    }

    /// Like `make_text_box`, but sets only the font and alignment. The colour and shadow stay the TextBox skin's, as in
    /// a game layout that sets neither.
    ///
    /// # Safety
    /// As `find_text_box`.
    pub unsafe fn make_label(
        &self,
        parent: *mut c_void,
        coord: &[i32; 4],
        anchor: u32,
        name: &CStr,
        font: &CStr,
        align: u32,
    ) -> Result<*mut c_void, String> {
        // SAFETY: the caller's contract.
        let widget = unsafe { self.create(parent, TEXT_BOX, TEXT_BOX, coord, anchor, name) };
        // SAFETY: the result of createWidgetT, null or a live widget.
        unsafe { check_made(widget, self.textbox_vtable, "TextBox") }?;
        // SAFETY: a live TextBox.
        unsafe {
            self.set_text_look(widget, font, align);
            self.ignore_input(widget);
        }
        Ok(widget)
    }

    /// Sets the colour of `widget`'s text.
    ///
    /// # Safety
    /// As `set_text_look`.
    pub unsafe fn set_text_colour(&self, widget: *mut c_void, colour: &[f32; 4]) {
        // SAFETY: the caller's contract; the setter copies the colour.
        unsafe { (self.set_colour)(widget, colour) };
    }

    /// Sets the font and alignment of `widget`'s text.
    ///
    /// # Safety
    /// `widget` is a live Retrofit TextBox, or a subclass that keeps TextBox's setters (such as Button), found or
    /// created during this frame. Call on the main thread.
    pub unsafe fn set_text_look(&self, widget: *mut c_void, font: &CStr, align: u32) {
        let font = MsvcString::over(font);
        // SAFETY: the caller's contract; the setters have the types of discovery's reference functions, and each
        // copies its argument.
        unsafe {
            (self.set_font)(widget, &font);
            (self.set_text_align)(widget, align);
        }
    }

    /// # Safety
    /// `widget` is a live Retrofit widget, found or created under a live parent during this frame. Call on the main
    /// thread.
    pub unsafe fn set_visible(&self, widget: *mut c_void, visible: bool) {
        // SAFETY: the caller's contract.
        unsafe { (self.set_visible)(widget, visible) };
    }

    /// # Safety
    /// `widget` is a live Retrofit TextBox, or a Button (which keeps TextBox's `setCaption`), found or created during
    /// this frame. Call on the main thread.
    pub unsafe fn write(&self, widget: *mut c_void, line: &CStr) {
        let text = MsvcString::over(line);
        // SAFETY: the caller's contract; the box copies the text before the call returns.
        unsafe { (self.caption)(widget, &text) };
    }

    /// Returns the widget named `name` under `parent`, or null.
    ///
    /// # Safety
    /// `parent` is a live MyGUI widget. Call on the main thread.
    pub unsafe fn find_named(&self, parent: *mut c_void, name: &CStr) -> *mut c_void {
        let name = MsvcString::over(name);
        // SAFETY: the caller's contract; findWidget keeps no pointer to the name.
        unsafe { (self.find)(parent, &name) }
    }

    /// Creates a widget of type `kind` and skin `skin` under `parent`, or returns null.
    ///
    /// # Safety
    /// As `find_named`.
    pub unsafe fn create(
        &self,
        parent: *mut c_void,
        kind: &CStr,
        skin: &CStr,
        coord: &[i32; 4],
        anchor: u32,
        name: &CStr,
    ) -> *mut c_void {
        let (kind, skin, name) = (
            MsvcString::over(kind),
            MsvcString::over(skin),
            MsvcString::over(name),
        );
        // SAFETY: the caller's contract; createWidgetT copies the strings and the coordinates.
        unsafe { (self.create)(parent, &kind, &skin, coord, anchor, &name) }
    }

    /// Clears both focus flags of `widget` so it never takes keyboard or mouse input from the game.
    ///
    /// # Safety
    /// `widget` is a live MyGUI widget. Call on the main thread.
    pub unsafe fn ignore_input(&self, widget: *mut c_void) {
        // SAFETY: the caller's contract; the focus setters belong to the WidgetInput base and take a pointer to it.
        unsafe {
            let input = widget.byte_add(WIDGET_INPUT_OFFSET);
            (self.need_key_focus)(input, false);
            (self.need_mouse_focus)(input, false);
        }
    }
}

/// Checks that `widget`, as returned by createWidgetT, is non-null and has the vtable of `class`.
///
/// # Safety
/// `widget` is null or a live MyGUI widget.
pub unsafe fn check_made(widget: *mut c_void, vtable: usize, class: &str) -> Result<(), String> {
    if widget.is_null() {
        return Err(format!("MyGUI made no {class}"));
    }
    // SAFETY: the caller's contract.
    unsafe { check_class(widget, vtable, class, c"") }
}

/// Checks that `widget` has the vtable of `class`. The error names the widget by `name` unless it is empty.
///
/// # Safety
/// `widget` is a live MyGUI widget.
pub unsafe fn check_class(
    widget: *mut c_void,
    vtable: usize,
    class: &str,
    name: &CStr,
) -> Result<(), String> {
    // SAFETY: the caller guarantees a live object, whose first qword is its vtable pointer.
    let found = unsafe { widget.cast::<usize>().read() };
    if found == vtable {
        return Ok(());
    }
    let what = match name.to_str() {
        Ok("") | Err(_) => "MyGUI made a widget with".to_owned(),
        Ok(name) => format!("the widget named {name} has"),
    };
    Err(format!("{what} the vtable {found:#x}, not {class}'s"))
}
