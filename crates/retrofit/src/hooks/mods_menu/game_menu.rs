//! Locates the parts of the game's main menu Retrofit works with each frame: the button panel with OPTIONS and EXIT
//! GAME, and the MODS button and panel if they already exist.

use std::ffi::{CStr, c_void};

use super::Hook;
use crate::game::build::{MENU_ROOT_OFFSET, WIDGET_COORD_OFFSET};
use crate::hooks::mygui::check_class;

/// The game's button panel and the buttons around the MODS button, by their names in `MainMenu.layout`.
pub const BUTTON_PANEL_NAME: &CStr = c"ButtonPanel";
pub const OPTIONS_NAME: &CStr = c"Options";
pub const EXIT_NAME: &CStr = c"Exit";
/// Names of Retrofit's button (in the button panel) and of its panel (under the menu root), used to find them again.
pub const BUTTON_NAME: &CStr = c"Retrofit.ModsButton";
pub const PANEL_NAME: &CStr = c"Retrofit.ModsPanel";

/// The menu as this frame's update left it.
#[derive(Debug)]
pub struct Menu {
    pub root: *mut c_void,
    /// The view's width and height, taken from the root.
    pub view: [i32; 2],
    pub button_panel: *mut c_void,
    pub exit: *mut c_void,
    /// OPTIONS' place in the button panel.
    pub options: [i32; 4],
    pub places: GamePlaces,
    /// The MODS button and the panel, if they exist yet.
    pub button: Option<*mut c_void>,
    pub panel: Option<*mut c_void>,
}

/// The places of the game widgets that the button moves: the button panel in the root, EXIT GAME in the button panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GamePlaces {
    pub button_panel: [i32; 4],
    pub exit: [i32; 4],
}

/// Why there is no usable menu this frame.
#[derive(Debug, PartialEq, Eq)]
pub enum NoMenu {
    /// The menu is not built yet.
    NotReady,
    /// Part of it is missing this frame; logged once per run.
    Wait(String),
    /// It differs from the game's layout; no button for the rest of the run.
    Foreign(String),
}

impl Hook {
    /// Finds the menu's button panel, OPTIONS and EXIT GAME in it, and Retrofit's button and panel if present, through
    /// the root pointer the game's own GuiBase reads and the widget names from the game's layout.
    ///
    /// # Safety
    /// As for `after_update`.
    pub(super) unsafe fn menu(&self, menu: *mut c_void) -> Result<Menu, NoMenu> {
        // SAFETY: the caller's contract; the live menu holds its root pointer at this offset (`build::menu_line`).
        let root = unsafe { menu.byte_add(MENU_ROOT_OFFSET).cast::<*mut c_void>().read() };
        if root.is_null() {
            return Err(NoMenu::NotReady);
        }
        let foreign = NoMenu::Foreign;
        // SAFETY: the menu's live root, and below it the live widgets findWidget returns; main thread.
        unsafe {
            check_class(root, self.widget_vtable, "Widget", c"MainMenu").map_err(foreign)?;
            let button_panel = self.mygui.find_named(root, BUTTON_PANEL_NAME);
            if button_panel.is_null() {
                return Err(NoMenu::Wait("the menu has no ButtonPanel".to_owned()));
            }
            check_class(
                button_panel,
                self.widget_vtable,
                "Widget",
                BUTTON_PANEL_NAME,
            )
            .map_err(foreign)?;
            let mut buttons = [OPTIONS_NAME, EXIT_NAME].map(|name| (name, std::ptr::null_mut()));
            for (name, button) in &mut buttons {
                *button = self.mygui.find_named(button_panel, name);
                if button.is_null() {
                    return Err(NoMenu::Wait(format!(
                        "the menu's ButtonPanel has no {}",
                        name.to_string_lossy()
                    )));
                }
                check_class(*button, self.button_vtable, "Button", name).map_err(foreign)?;
            }
            let [(_, options), (_, exit)] = buttons;
            let button = self.found(button_panel, BUTTON_NAME, self.button_vtable, "Button")?;
            let panel = self.found(root, PANEL_NAME, self.widget_vtable, "Widget")?;
            let [_, _, width, height] = coord_of(root);
            Ok(Menu {
                root,
                view: [width, height],
                button_panel,
                exit,
                options: coord_of(options),
                places: GamePlaces {
                    button_panel: coord_of(button_panel),
                    exit: coord_of(exit),
                },
                button,
                panel,
            })
        }
    }

    /// The widget named `name` under `parent`, if any; `Foreign` if it is not of `class`.
    ///
    /// # Safety
    /// `parent` is a live widget. Main thread only.
    unsafe fn found(
        &self,
        parent: *mut c_void,
        name: &CStr,
        vtable: usize,
        class: &str,
    ) -> Result<Option<*mut c_void>, NoMenu> {
        // SAFETY: the caller's contract.
        let widget = unsafe { self.mygui.find_named(parent, name) };
        if widget.is_null() {
            return Ok(None);
        }
        // SAFETY: a live widget returned by findWidget.
        unsafe { check_class(widget, vtable, class, name) }.map_err(NoMenu::Foreign)?;
        Ok(Some(widget))
    }
}

/// A widget's coordinates within its parent (`build::menu_line`).
///
/// # Safety
/// `widget` is a live MyGUI widget. Main thread only.
pub unsafe fn coord_of(widget: *mut c_void) -> [i32; 4] {
    // SAFETY: the caller's contract; four i32 in the live widget at an offset that discovery's digests pin down.
    unsafe {
        widget
            .byte_add(WIDGET_COORD_OFFSET)
            .cast::<[i32; 4]>()
            .read_unaligned()
    }
}
