//! Creates and positions the buttons' and the panel's widgets through MyGUI. Everything here runs outside
//! `catch_unwind` (`hooks::mygui`), so none of it may panic.

mod body;

use std::ffi::{CStr, c_void};

use super::Hook;
use super::body::{BUTTON, Body, IDLE_BUTTON_SKIN, IMAGE_BOX, PLAIN_SKIN, WIDGET};
use super::game_menu::{BUTTON_NAME, Menu, PANEL_NAME, coord_of};
use super::layout::PanelPlaces;
use super::motion::{DIM_COLOUR, Pose};
use crate::hooks::msvc::MsvcString;
use crate::hooks::mygui::check_made;
use crate::log;
use crate::notice::RETRY_BUTTON;

/// The dimmer over the menu behind the panel. The name only makes the widget identifiable.
const DIMMER_NAME: &CStr = c"Retrofit.ModsDimmer";
/// The game's names for the caption and the icon inside each of its menu buttons (`MainMenu.layout`).
const CAPTION_NAME: &CStr = c"ButtonCaption";
const ICON_NAME: &CStr = c"ButtonIcon";
const MENU_BUTTON_SKIN: &CStr = c"MenuButton";
/// The Workshop icon from the game's mod lists, present under this name in every resolution folder.
const MODS_ICON: &CStr = c"IconMods.png";
/// The game's loop icon (two arrows in a circle) from the sequence controller, also in every resolution folder. It is
/// white like the menu's own icons, but drawn to the edges of the image where theirs keep a margin.
pub(super) const RETRY_ICON: &CStr = c"gui_controller_loop.png";
/// The RETRY UPDATE button. The name only makes the widget identifiable; the button is tracked through the MODS
/// button it is created with.
const RETRY_NAME: &CStr = c"Retrofit.RetryButton";
/// The menu button caption font and alignment, `Left VCenter` (MyGUI's `Align::Left` is 2, `VCenter` is 0), and
/// CLOSE's, centred like the challenge builder's buttons.
pub(super) const CAPTION_FONT: &CStr = c"SM_ButtonLarge";
const CAPTION_ALIGN: u32 = 2;
pub(super) const CLOSE_FONT: &CStr = c"SM_ButtonSmall";
const CLOSE_ALIGN: u32 = 0;
const BUTTON_TEXT: &CStr = c"MODS";
const TITLE_TEXT: &CStr = c"MODS";
const CLOSE_TEXT: &CStr = c"CLOSE";
/// MyGUI's `Align::Left | Align::Top`: no widget here resizes or moves with its parent.
const ANCHOR: u32 = 2 | 8;
/// MyGUI's `WidgetStyle::Overlapped`. A Child widget is drawn in its parent's layer node, where all text is drawn after
/// all images, so the menu's captions and version line showed through the panel. An Overlapped widget gets its own node
/// under the parent's, drawn after it, text included.
const OVERLAPPED: i32 = 2;
/// The colour the game's code gives its menu captions, normally and under the mouse (measured on OPTIONS in the
/// 1080p menu: #FFD64F, #52492F).
pub(super) const CAPTION_COLOUR: [f32; 4] = [1.0, 214.0 / 255.0, 79.0 / 255.0, 1.0];
pub(super) const CAPTION_LIT: [f32; 4] = [82.0 / 255.0, 73.0 / 255.0, 47.0 / 255.0, 1.0];
/// The icon tints. The game's menu icons are white and tinted like their captions, but IconMods.png is already
/// rgb(255, 212, 74), so it needs no tint when unlit, and the lit tint scales it to the lit caption colour.
pub(super) const ICON_UNLIT: [f32; 4] = [1.0; 4];
pub(super) const ICON_LIT: [f32; 4] = [82.0 / 255.0, 73.0 / 212.0, 47.0 / 74.0, 1.0];
/// The panel body and header greys.
const BODY_COLOUR: [f32; 4] = [39.0 / 255.0, 43.0 / 255.0, 47.0 / 255.0, 1.0];
const HEADER_COLOUR: [f32; 4] = [33.0 / 255.0, 36.0 / 255.0, 41.0 / 255.0, 1.0];

/// One of Retrofit's buttons in the game's button panel.
pub(super) struct ButtonKind {
    name: &'static CStr,
    text: &'static CStr,
    icon: &'static CStr,
    /// The icon's tints, unlit and lit.
    tints: [[f32; 4]; 2],
    /// The icon's margin on each side, as a fraction of EXIT GAME's icon size.
    icon_margin: f64,
    /// Whether the caption may extend to the button's right edge. On a 4:3 screen the game's caption area is slightly
    /// narrower than "RETRY UPDATE".
    wide: bool,
}

pub(super) const MODS: ButtonKind = ButtonKind {
    name: BUTTON_NAME,
    text: BUTTON_TEXT,
    icon: MODS_ICON,
    tints: [ICON_UNLIT, ICON_LIT],
    icon_margin: 0.0,
    wide: false,
};
pub(super) const RETRY: ButtonKind = ButtonKind {
    name: RETRY_NAME,
    text: RETRY_BUTTON,
    icon: RETRY_ICON,
    tints: [CAPTION_COLOUR, CAPTION_LIT],
    icon_margin: 1.0 / 15.0,
    wide: true,
};

/// A button's caption and icon, which change colour as the mouse enters and leaves the button.
#[derive(Clone, Copy, Debug)]
pub struct ButtonDress {
    pub caption: *mut c_void,
    pub icon: *mut c_void,
    /// The icon's tints, unlit and lit.
    tints: [[f32; 4]; 2],
}

/// The panel's widgets: the dimmer and the panel under the menu root, the rest inside the panel.
#[derive(Debug)]
pub struct PanelWidgets {
    pub dimmer: *mut c_void,
    pub panel: *mut c_void,
    pub header: *mut c_void,
    pub icon: *mut c_void,
    pub title: *mut c_void,
    pub close: *mut c_void,
    /// The body's widgets, in `Body` order.
    pub body: Vec<*mut c_void>,
}

impl Hook {
    /// Creates a button of `kind` at `place`, with caption and icon laid out like EXIT GAME's, and watches its clicks.
    /// If MyGUI creates something else or the click cannot be watched, hides whatever was created and returns the
    /// reason.
    ///
    /// # Safety
    /// `menu` is the live menu found in this update. Main thread only.
    pub(super) unsafe fn make_button(
        &self,
        menu: &Menu,
        place: [i32; 4],
        kind: &ButtonKind,
    ) -> Result<(*mut c_void, ButtonDress), String> {
        // SAFETY: the caller's contract.
        let button = unsafe {
            self.mygui.create(
                menu.button_panel,
                BUTTON,
                MENU_BUTTON_SKIN,
                &place,
                ANCHOR,
                kind.name,
            )
        };
        // SAFETY: the widget createWidgetT returned, if any: the button just created in the live menu.
        let dress = unsafe {
            check_made(button, self.button_vtable, "Button")
                .and_then(|()| self.dress_button(menu.exit, button, place[2], kind))
                .inspect_err(|_| self.hide_made(button))?
        };
        Ok((button, dress))
    }

    /// Colours the button's caption and icon the way the game colours its own, with or without the mouse over it.
    ///
    /// # Safety
    /// `dress` belongs to a live button. Main thread only.
    pub(super) unsafe fn light_button(&self, dress: &ButtonDress, lit: bool) {
        let [unlit, lit_up] = &dress.tints;
        let (caption, icon) = if lit {
            (&CAPTION_LIT, lit_up)
        } else {
            (&CAPTION_COLOUR, unlit)
        };
        // SAFETY: the caller's contract; the setters copy the colours.
        unsafe {
            self.mygui.set_text_colour(dress.caption, caption);
            (self.set_colour)(dress.icon, icon);
        }
    }

    /// Adds the caption and icon of `kind` to `button` at the positions of EXIT GAME's own, and watches its clicks.
    /// `width` is the button's width.
    ///
    /// # Safety
    /// `exit` is the live EXIT GAME and `button` the live button just created. Main thread only.
    unsafe fn dress_button(
        &self,
        exit: *mut c_void,
        button: *mut c_void,
        width: i32,
        kind: &ButtonKind,
    ) -> Result<ButtonDress, String> {
        // SAFETY: the caller's contract, and each widget created here is checked before it is used.
        unsafe {
            let caption = self
                .mygui
                .find_text_box(exit, CAPTION_NAME)?
                .ok_or("EXIT GAME has no ButtonCaption")?;
            let icon = self.mygui.find_named(exit, ICON_NAME);
            if icon.is_null() {
                return Err("EXIT GAME has no ButtonIcon".to_owned());
            }
            let mut caption = coord_of(caption);
            if kind.wide {
                caption[2] = caption[2].max(width - caption[0]);
            }
            let label = self.mygui.make_label(
                button,
                &caption,
                ANCHOR,
                c"",
                CAPTION_FONT,
                CAPTION_ALIGN,
            )?;
            self.mygui.write(label, kind.text);
            // The game colours its captions in code, not in the layout, so a new TextBox starts out white.
            self.mygui.set_text_colour(label, &CAPTION_COLOUR);
            let icon =
                self.make_icon(button, &inside(coord_of(icon), kind.icon_margin), kind.icon)?;
            (self.set_colour)(icon, &kind.tints[0]);
            (self.watch)(button)?;
            Ok(ButtonDress {
                caption: label,
                icon,
                tints: kind.tints,
            })
        }
    }

    /// Creates the icon `texture` under `parent` at `coord`, ignoring keyboard and mouse input.
    ///
    /// # Safety
    /// `parent` is a live widget of Retrofit's. Main thread only.
    unsafe fn make_icon(
        &self,
        parent: *mut c_void,
        coord: &[i32; 4],
        texture: &CStr,
    ) -> Result<*mut c_void, String> {
        // SAFETY: the caller's contract.
        let icon = unsafe {
            self.mygui
                .create(parent, IMAGE_BOX, IMAGE_BOX, coord, ANCHOR, c"")
        };
        // SAFETY: the widget createWidgetT returned, if any.
        unsafe { check_made(icon, self.image_box_vtable, "ImageBox") }?;
        let texture = MsvcString::over(texture);
        // SAFETY: the ImageBox just created; setImageTexture copies the name.
        unsafe {
            self.mygui.ignore_input(icon);
            (self.set_image_texture)(icon, &texture);
        }
        Ok(icon)
    }

    /// Creates the dimmer over the menu, transparent and ignoring clicks, then the panel above it under `root` at
    /// `places`: its tint, the header with icon, title and CLOSE (whose clicks are watched), and `body`'s widgets. The
    /// panel takes the mouse, so clicks on it never reach anything behind it.
    ///
    /// # Safety
    /// `root` is the live menu's root. Main thread only.
    pub(super) unsafe fn make_panel(
        &self,
        root: *mut c_void,
        places: &PanelPlaces,
        body: &Body,
    ) -> Result<PanelWidgets, String> {
        // SAFETY: the caller's contract, and each widget created here is checked before it is used.
        unsafe {
            let dimmer = self.overlap(root, WIDGET, PLAIN_SKIN, &places.dimmer, DIMMER_NAME);
            check_made(dimmer, self.widget_vtable, "Widget")
                .inspect_err(|_| self.hide_made(dimmer))?;
            self.mygui.ignore_input(dimmer);
            (self.set_colour)(dimmer, &DIM_COLOUR);
            (self.set_alpha)(dimmer, 0.0);
            let panel = self.overlap(root, WIDGET, PLAIN_SKIN, &places.panel, PANEL_NAME);
            check_made(panel, self.widget_vtable, "Widget")
                .and_then(|()| self.fill_panel(dimmer, panel, places, body))
                .inspect_err(|_| {
                    self.hide_made(dimmer);
                    self.hide_made(panel);
                })
        }
    }

    /// Hides the widget MyGUI just created, if any. Whatever its class, it is a Widget, so `setVisible` applies.
    ///
    /// # Safety
    /// `made` is null or a live widget MyGUI just created. Main thread only.
    unsafe fn hide_made(&self, made: *mut c_void) {
        if !made.is_null() {
            // SAFETY: the caller's contract.
            unsafe { self.mygui.set_visible(made, false) };
        }
    }

    /// Creates an Overlapped widget of `kind` in `skin` named `name` under `parent` at `coord`, on no layer of its own.
    /// Returns null on failure.
    ///
    /// # Safety
    /// `parent` is the live menu's root or a live widget under it. Main thread only.
    unsafe fn overlap(
        &self,
        parent: *mut c_void,
        kind: &CStr,
        skin: &CStr,
        coord: &[i32; 4],
        name: &CStr,
    ) -> *mut c_void {
        let (kind, skin, layer, name) = (
            MsvcString::over(kind),
            MsvcString::over(skin),
            MsvcString::over(c""),
            MsvcString::over(name),
        );
        // SAFETY: the caller's contract; baseCreateWidget copies the strings and the coordinates.
        unsafe {
            (self.base_create)(
                parent, OVERLAPPED, &kind, &skin, coord, ANCHOR, &layer, &name, false,
            )
        }
    }

    /// Tints the newly created `panel` and fills it with the header widgets and `body`'s widgets.
    ///
    /// # Safety
    /// `panel` is the live panel just created. Main thread only.
    unsafe fn fill_panel(
        &self,
        dimmer: *mut c_void,
        panel: *mut c_void,
        places: &PanelPlaces,
        body: &Body,
    ) -> Result<PanelWidgets, String> {
        // SAFETY: the caller's contract, and each widget created here is checked before it is used.
        unsafe {
            (self.set_colour)(panel, &BODY_COLOUR);
            let header = self
                .mygui
                .create(panel, WIDGET, PLAIN_SKIN, &places.header, ANCHOR, c"");
            check_made(header, self.widget_vtable, "Widget")?;
            self.mygui.ignore_input(header);
            (self.set_colour)(header, &HEADER_COLOUR);
            let icon = self.make_icon(panel, &places.icon, MODS_ICON)?;
            let title = self.mygui.make_label(
                panel,
                &places.title,
                ANCHOR,
                c"",
                CAPTION_FONT,
                CAPTION_ALIGN,
            )?;
            self.mygui.write(title, TITLE_TEXT);
            let close =
                self.mygui
                    .create(panel, BUTTON, IDLE_BUTTON_SKIN, &places.close, ANCHOR, c"");
            check_made(close, self.button_vtable, "Button")?;
            self.mygui.set_text_look(close, CLOSE_FONT, CLOSE_ALIGN);
            self.mygui.write(close, CLOSE_TEXT);
            (self.watch)(close)?;
            let body = self.make_body(panel, body)?;
            log::line("mods panel: made");
            Ok(PanelWidgets {
                dimmer,
                panel,
                header,
                icon,
                title,
                close,
                body,
            })
        }
    }

    /// Moves the dimmer, the panel and the header widgets to `places`. Body widgets are moved through their looks.
    ///
    /// # Safety
    /// `widgets` belong to the live menu's panel. Main thread only.
    pub(super) unsafe fn place_panel(&self, widgets: &PanelWidgets, places: &PanelPlaces) {
        let moves = [
            (widgets.dimmer, places.dimmer),
            (widgets.panel, places.panel),
            (widgets.header, places.header),
            (widgets.icon, places.icon),
            (widgets.title, places.title),
            (widgets.close, places.close),
        ];
        for (widget, [left, top, width, height]) in moves {
            // SAFETY: the caller's contract.
            unsafe { (self.set_coord)(widget, left, top, width, height) };
        }
    }

    /// Offsets the panel from its place in `places` by `pose.shift`, sets the dimmer to `pose.dim`, and hides both once
    /// `pose.gone`.
    ///
    /// # Safety
    /// As for `place_panel`.
    pub(super) unsafe fn pose_panel(
        &self,
        widgets: &PanelWidgets,
        places: &PanelPlaces,
        pose: Pose,
    ) {
        let [left, top, width, height] = places.panel;
        // SAFETY: the caller's contract.
        unsafe {
            (self.set_coord)(widgets.panel, pose.left(left, width), top, width, height);
            (self.set_alpha)(widgets.dimmer, pose.dim);
            if pose.gone {
                self.mygui.set_visible(widgets.panel, false);
                self.mygui.set_visible(widgets.dimmer, false);
            }
        }
    }
}

/// Shrinks `place` by `margin`, a fraction of its width and height, on each side.
fn inside([left, top, width, height]: [i32; 4], margin: f64) -> [i32; 4] {
    let share = |side: i32| (f64::from(side) * margin).round() as i32;
    let (across, down) = (share(width), share(height));
    [
        left + across,
        top + down,
        width - 2 * across,
        height - 2 * down,
    ]
}
