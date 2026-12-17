//! The body's widgets on the MyGUI side: created once in the panel in `Body` order, then updated only where a widget's
//! look changed; also reads back the search text. Everything here runs outside `catch_unwind` (`hooks::mygui`), so
//! none of it may panic.

use std::ffi::{CString, c_void};

use super::super::Hook;
use super::super::body::{Body, Kind, Look, Parent, Spec, Takes};
use super::super::glyphs::Fitted;
use super::ANCHOR;
use crate::game::build::{TEXTBOX_SET_FONT_SLOT, TEXTBOX_SET_TEXT_ALIGN_SLOT};
use crate::hooks::msvc::MsvcString;
use crate::hooks::mygui::{AlignFn, TextFn, check_made, ustring};

/// The most UTF-16 units of search text read; MyGUI's EditBox holds at most 2048 by default.
const MOST_TYPED: usize = 2048;

impl Hook {
    /// Creates `body`'s widgets in `panel` with their initial looks and watches the clicks of those that take them.
    /// Returns the reason if MyGUI creates something else or a click cannot be watched.
    ///
    /// # Safety
    /// `panel` is Retrofit's live panel, just created. Main thread only.
    pub(super) unsafe fn make_body(
        &self,
        panel: *mut c_void,
        body: &Body,
    ) -> Result<Vec<*mut c_void>, String> {
        let mut widgets: Vec<*mut c_void> = Vec::with_capacity(body.specs.len());
        for (spec, look) in body.specs.iter().zip(&body.looks) {
            let parent = match spec.parent {
                Parent::Panel => panel,
                Parent::Widget(index) => *widgets
                    .get(index)
                    .ok_or_else(|| format!("a widget's parent {index} is not made before it"))?,
            };
            // SAFETY: the caller's contract; a parent created above is live in the panel.
            let widget = unsafe {
                let kind = spec.kind.name();
                if spec.overlaps {
                    self.overlap(parent, kind, spec.skin, &look.coord, c"")
                } else {
                    self.mygui
                        .create(parent, kind, spec.skin, &look.coord, ANCHOR, c"")
                }
            };
            let (vtable, class) = self.class_of(spec.kind);
            // SAFETY: the widget createWidgetT returned, if any.
            unsafe { check_made(widget, vtable, class) }?;
            // SAFETY: the live widget just created, of `spec`'s class.
            unsafe {
                self.dress(widget, spec)?;
                self.carry_look(widget, spec, None, look);
            }
            widgets.push(widget);
        }
        Ok(widgets)
    }

    /// Updates each widget whose look in `new` differs from `old`.
    ///
    /// # Safety
    /// `widgets` are the live panel's body widgets, created from `specs` and currently showing `old`. Main thread
    /// only.
    pub(in crate::hooks::mods_menu) unsafe fn change_body(
        &self,
        widgets: &[*mut c_void],
        specs: &[Spec],
        old: &[Look],
        new: &[Look],
    ) {
        for (((&widget, spec), old), new) in widgets.iter().zip(specs).zip(old).zip(new) {
            if old != new {
                // SAFETY: the caller's contract.
                unsafe { self.carry_look(widget, spec, Some(old), new) };
            }
        }
    }

    /// The text typed in the search `edit_box`, with `##` turned back into `#`: an EditBox stores it doubled, since a
    /// single `#` starts MyGUI colour markup. `None` if the widget is not an EditBox or the text is too long.
    ///
    /// # Safety
    /// `edit_box` is a live widget of the panel's body. Main thread only.
    pub(in crate::hooks::mods_menu) unsafe fn typed(
        &self,
        edit_box: *mut c_void,
    ) -> Option<String> {
        // SAFETY: the caller's contract; the vtable check only guards against a mistake there.
        unsafe { check_made(edit_box, self.edit_box_vtable, "EditBox") }.ok()?;
        // SAFETY: a live EditBox; getCaption returns a reference to its own UString, valid until it next changes.
        let units = unsafe { ustring::units((self.get_caption)(edit_box), MOST_TYPED) }?;
        Some(String::from_utf16_lossy(&units).replace("##", "#"))
    }

    /// The vtable a widget of `kind` must have, and its class name.
    fn class_of(&self, kind: Kind) -> (usize, &'static str) {
        match kind {
            Kind::Widget => (self.widget_vtable, "Widget"),
            Kind::Button => (self.button_vtable, "Button"),
            Kind::TextBox => (self.mygui.textbox_vtable, "TextBox"),
            Kind::ImageBox => (self.image_box_vtable, "ImageBox"),
            Kind::EditBox => (self.edit_box_vtable, "EditBox"),
        }
    }

    /// Sets the font and input handling of a newly created `widget`.
    ///
    /// # Safety
    /// `widget` is the live widget just created from `spec`. Main thread only.
    unsafe fn dress(&self, widget: *mut c_void, spec: &Spec) -> Result<(), String> {
        if let Some((font, align)) = spec.text {
            if spec.kind == Kind::EditBox {
                let font = MsvcString::over(font);
                // SAFETY: a live EditBox. Its overrides of setFontName and setTextAlign, which apply them to its text
                // area, sit in the vtable slots TextBox declares (EditBox derives from TextBox). Each copies its
                // argument.
                unsafe {
                    let slots = self.edit_box_vtable as *const usize;
                    let set_font = std::mem::transmute::<usize, TextFn>(
                        slots.add(TEXTBOX_SET_FONT_SLOT as usize).read(),
                    );
                    let set_text_align = std::mem::transmute::<usize, AlignFn>(
                        slots.add(TEXTBOX_SET_TEXT_ALIGN_SLOT as usize).read(),
                    );
                    set_font(widget, &font);
                    set_text_align(widget, align);
                }
            } else {
                // SAFETY: a live TextBox, or a Button, which inherits TextBox's setters.
                unsafe { self.mygui.set_text_look(widget, font, align) };
            }
        }
        match spec.takes {
            // SAFETY: the caller's contract.
            Takes::Nothing => unsafe { self.mygui.ignore_input(widget) },
            // SAFETY: as above; every widget that takes clicks is a Button.
            Takes::Click(_) => unsafe { (self.watch)(widget) }?,
            Takes::Typing => {}
        }
        Ok(())
    }

    /// Applies the parts of `new` that differ from `old`, the widget's current look. A newly created widget has no
    /// `old` and is already at `new`'s place, visible, and in `spec`'s font.
    ///
    /// # Safety
    /// `widget` is a live widget of the panel's body, created from `spec`. Main thread only.
    unsafe fn carry_look(&self, widget: *mut c_void, spec: &Spec, old: Option<&Look>, new: &Look) {
        let first = old.is_none();
        let colour = new
            .colour
            .filter(|_| first || old.is_some_and(|old| old.colour != new.colour));
        let text = new
            .text
            .as_deref()
            .filter(|_| first || old.is_some_and(|old| old.text != new.text));
        let texture = new
            .texture
            .as_deref()
            .filter(|_| first || old.is_some_and(|old| old.texture != new.texture));
        // SAFETY: the caller's contract; each setter copies its argument.
        unsafe {
            if old.is_some_and(|old| old.coord != new.coord) {
                let [left, top, width, height] = new.coord;
                (self.set_coord)(widget, left, top, width, height);
            }
            if old.map_or(!new.visible, |old| old.visible != new.visible) {
                self.mygui.set_visible(widget, new.visible);
            }
            if let Some(colour) = colour {
                if spec.kind == Kind::TextBox {
                    (self.mygui.set_colour)(widget, &colour);
                } else {
                    (self.set_colour)(widget, &colour);
                }
            }
            if let Some(text) = text {
                let was = old.and_then(|old| old.text.as_deref());
                self.write_look(widget, spec, was, text);
            }
            if let Some(Ok(texture)) = texture.map(CString::new) {
                let texture = MsvcString::over(&texture);
                (self.set_image_texture)(widget, &texture);
            }
        }
    }

    /// Sets `widget`'s text to `text` (previously `was`), fitted to what its font can draw (`glyphs`). Switches to a
    /// fallback font when the text needs one and back to the widget's own when it no longer does. Each '#' is doubled,
    /// since MyGUI reads a single one as the start of a colour code or a language tag.
    ///
    /// # Safety
    /// As for `carry_look`.
    unsafe fn write_look(&self, widget: *mut c_void, spec: &Spec, was: Option<&str>, text: &str) {
        let mut fitted = Fitted::default();
        if let Some((font, align)) = spec.text.filter(|_| spec.kind != Kind::EditBox) {
            fitted = (self.fit)(text, font);
            let worn = was.and_then(|was| (self.fit)(was, font).font);
            if fitted.font != worn {
                let font = fitted.font.as_deref().unwrap_or(font);
                // SAFETY: the caller's contract; a TextBox or a Button, which inherits TextBox's setters.
                unsafe { self.mygui.set_text_look(widget, font, align) };
            }
        }
        let text = fitted.text.as_deref().unwrap_or(text).replace('#', "##");
        if let Ok(text) = CString::new(text) {
            // SAFETY: as above.
            unsafe { self.mygui.write(widget, &text) };
        }
    }
}
