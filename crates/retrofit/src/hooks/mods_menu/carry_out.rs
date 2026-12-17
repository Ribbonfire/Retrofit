//! Applies a frame's change through MyGUI, and backs out cleanly when part of it fails. Everything here runs outside
//! `catch_unwind` (`hooks::mygui`), so none of it may panic.

use std::ffi::c_void;

use super::body::Body;
use super::game_menu::{Menu, coord_of};
use super::layout::PanelPlaces;
use super::panel::{MODS, RETRY};
use super::plan::{Change, Make, PanelChange};
use super::redraw::Effect;
use super::{Hook, MadeButton, MenuState, Panel};
use crate::log;

impl Hook {
    /// Applies `change` to `menu` through MyGUI and records the result in `state`.
    ///
    /// # Safety
    /// `change` was planned this frame for `menu`, the live menu found in this update. Main thread only.
    pub(super) unsafe fn carry_out(&self, state: &mut MenuState, menu: &Menu, change: Change) {
        if let Some(make) = &change.make {
            // SAFETY: the caller's contract.
            if let Err(why) = unsafe { self.make_buttons(state, menu, make) } {
                // SAFETY: no button is kept, and a kept panel is hidden only if it belongs to this menu.
                return unsafe { self.retreat(state, menu, &why) };
            }
        }
        if change.drop_retry
            && let Some(button) = state.retry.take()
        {
            // SAFETY: the kept button belongs to this menu; it was created there next to the MODS button found in it.
            unsafe {
                self.mygui.set_visible(button.widget, false);
                self.close_room(menu, button);
            }
        }
        let mut body = change.body;
        match change.panel {
            PanelChange::Keep => {}
            PanelChange::Open(places) => {
                (self.refresh_fonts)();
                // SAFETY: the caller's contract.
                unsafe { (self.open_pictures)() };
                // SAFETY: the caller's contract; the kept panel belongs to this menu.
                if let Err(why) = unsafe { self.show(state, menu.root, places, &mut body) } {
                    // SAFETY: the kept button is in this menu, either found there or created above.
                    return unsafe { self.retreat(state, menu, &why) };
                }
                state.open = true;
                (self.take_escape)(true);
            }
            // The slide-out hides the panel once it is off-screen.
            PanelChange::Close => {
                state.open = false;
                state.escape_closed = state.escape.is_down();
                (self.take_escape)(state.escape_closed);
            }
            PanelChange::Move(places) => {
                if let Some(panel) = &mut state.panel {
                    // SAFETY: as above.
                    unsafe { self.place_panel(&panel.widgets, &places) };
                    panel.places = places;
                }
            }
        }
        if let (Some(body), Some(panel)) = (body, &mut state.panel) {
            // SAFETY: this menu's panel, whose body currently has the kept looks.
            unsafe {
                self.change_body(&panel.widgets.body, &panel.specs, &panel.looks, &body.looks)
            };
            panel.looks = body.looks;
        }
        for (light, button) in [
            (change.light, &mut state.button),
            (change.light_retry, &mut state.retry),
        ] {
            if let (Some(lit), Some(button)) = (light, button) {
                // SAFETY: the kept button belongs to this menu: found there, created next to one found there, or
                // created above.
                unsafe { self.light_button(&button.dress, lit) };
                button.lit = lit;
            }
        }
        if let (Some(pose), Some(panel)) = (change.pose, &state.panel) {
            // SAFETY: this menu's panel, at the layout just applied.
            unsafe { self.pose_panel(&panel.widgets, &panel.places, pose) };
        }
        for effect in change.effects {
            match effect {
                Effect::Switch(part, on) => (self.parts.switch)(part, on),
                Effect::AllOn => (self.parts.all_on)(),
                Effect::Skins(shown) => (self.parts.show_skins)(shown),
                Effect::Ask(ask) => (self.workshop.ask)(ask),
                Effect::Retry => (self.retry.press)(),
            }
        }
    }

    /// Creates the MODS button in EXIT GAME's place and, if requested, RETRY UPDATE under it, and only then makes room
    /// for them. A failure to create RETRY UPDATE costs only that button.
    ///
    /// # Safety
    /// `menu` is the live menu found in this update and `make` was planned for it. Main thread only.
    unsafe fn make_buttons(
        &self,
        state: &mut MenuState,
        menu: &Menu,
        make: &Make,
    ) -> Result<(), String> {
        let Make { room, retry } = make;
        let made = |(widget, dress)| MadeButton {
            widget,
            dress,
            lit: false,
        };
        // SAFETY: the caller's contract.
        state.button = Some(made(unsafe { self.make_button(menu, room.row(0), &MODS) }?));
        let mut buttons = 1;
        log::line("mods button: made in EXIT GAME's place, EXIT GAME one step lower");
        if *retry {
            // SAFETY: as above.
            match unsafe { self.make_button(menu, room.row(1), &RETRY) } {
                Ok(button) => {
                    state.retry = Some(made(button));
                    buttons = 2;
                    log::line("retry button: made under MODS, EXIT GAME one more step lower");
                }
                Err(why) => {
                    log::line(&format!("retry button: none, {why}"));
                    (self.retry.withdraw)();
                }
            }
        }
        // SAFETY: as above.
        unsafe { self.place(menu, room.panel(buttons), room.row(buttons)) };
        Ok(())
    }

    /// Moves EXIT GAME up into the place `button` vacates and shrinks the button panel to match. Positions are read
    /// from the widgets, since the view may have been resized after the button was created.
    ///
    /// # Safety
    /// `button` is live in `menu`, the live menu found in this update. Main thread only.
    unsafe fn close_room(&self, menu: &Menu, button: MadeButton) {
        // SAFETY: the caller's contract.
        unsafe {
            let left = coord_of(button.widget);
            let up = coord_of(menu.exit)[1] - left[1];
            let [x, y, width, height] = coord_of(menu.button_panel);
            self.place(menu, [x, y, width, height - up], left);
        }
    }

    /// Moves the button panel to `panel` and EXIT GAME to `exit`.
    ///
    /// # Safety
    /// `menu` is the live menu found in this update. Main thread only.
    unsafe fn place(&self, menu: &Menu, panel: [i32; 4], exit: [i32; 4]) {
        for (widget, [left, top, width, height]) in [(menu.button_panel, panel), (menu.exit, exit)]
        {
            // SAFETY: the caller's contract.
            unsafe { (self.set_coord)(widget, left, top, width, height) };
        }
    }

    /// Shows the panel at `places`. The first time, the panel is created under `root` from `body`, which is taken.
    ///
    /// # Safety
    /// `root` is the live menu's root and any kept panel is under it. Main thread only.
    unsafe fn show(
        &self,
        state: &mut MenuState,
        root: *mut c_void,
        places: PanelPlaces,
        body: &mut Option<Body>,
    ) -> Result<(), String> {
        match &mut state.panel {
            Some(panel) => {
                // SAFETY: the caller's contract.
                unsafe {
                    if panel.places != places {
                        self.place_panel(&panel.widgets, &places);
                        panel.places = places;
                    }
                    self.mygui.set_visible(panel.widgets.dimmer, true);
                    self.mygui.set_visible(panel.widgets.panel, true);
                }
            }
            None => {
                let body = body.take().ok_or("the panel has no body to make")?;
                // SAFETY: the caller's contract.
                let widgets = unsafe { self.make_panel(root, &places, &body) }?;
                state.panel = Some(Panel {
                    widgets,
                    places,
                    specs: body.specs,
                    looks: body.looks,
                });
            }
        }
        Ok(())
    }

    /// Gives up after removing every trace from the menu: the buttons and the panel are hidden, and the button panel and
    /// EXIT GAME go back where the game had them, so no dead button is left behind.
    ///
    /// # Safety
    /// Any buttons kept in `state` are live in `menu`, the live menu found in this update. Main thread only.
    pub(super) unsafe fn retreat(&self, state: &MenuState, menu: &Menu, why: &str) {
        // SAFETY: the caller's contract.
        unsafe {
            self.hide_panel(state, menu);
            for button in [state.button, state.retry].into_iter().flatten() {
                self.mygui.set_visible(button.widget, false);
            }
            if let Some(button) = state.button {
                self.close_room(menu, button);
            }
        }
        self.give_up(why);
    }

    /// Hides the kept panel, wherever it is in its slide, if it is the one in `menu`.
    ///
    /// # Safety
    /// `menu` is the live menu found in this update. Main thread only.
    pub(super) unsafe fn hide_panel(&self, state: &MenuState, menu: &Menu) {
        let panel = state.panel.as_ref().map(|panel| &panel.widgets);
        if let Some(widgets) = panel.filter(|widgets| Some(widgets.panel) == menu.panel) {
            // SAFETY: the panel returned by findWidget in this update, and the dimmer created with it under the same
            // root.
            unsafe {
                self.mygui.set_visible(widgets.panel, false);
                self.mygui.set_visible(widgets.dimmer, false);
            }
        }
    }
}
