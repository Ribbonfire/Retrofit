//! The places of what Retrofit shows: the popup, the alert, the readout, the main menu's line and the MODS menu,
//! with the MyGUI functions they share.

use super::Places;
use crate::game::build::{
    AlertSites, MenuLineSites, ModsMenuSites, MyGuiSites, PopupSites, ReadoutSites, StripSites,
};
use crate::game::discover::Missing;
use crate::game::discover::reference::{function, place};

const POPUP_MANAGER_NAME: &str = "PopUpManager's instance";
const ALERT_MANAGER_NAME: &str = "InGameGuiManager's instance";

impl Places<'_> {
    pub(super) fn popup(&self) -> Result<PopupSites, Missing> {
        let menu = self.slot(function::MAIN_MENU_UPDATE)?;
        let manager = self.slot(function::OK_POPUP)?;
        let manager_read = self.site(place::POPUP_MANAGER_READ)?;
        let manager_instance_rva = self.instance(&manager_read, POPUP_MANAGER_NAME)?;
        Ok(PopupSites {
            menu_update_slot_rva: menu.rva,
            menu_update: self.site(place::MAIN_MENU_UPDATE)?,
            manager_read,
            manager_instance_rva,
            manager_vtable_rva: manager.vtable,
            ok_popup: self.site(place::OK_POPUP)?,
            // Optional: without it a notice still shows, with an OK button only.
            yes_no_popup: self.site(place::YES_NO_POPUP).ok(),
        })
    }

    pub(super) fn alert(&self) -> Result<AlertSites, Missing> {
        let play = self.slot(function::PLAY_STATE_UPDATE)?;
        let start = self.slot(function::PLAY_STATE_START)?;
        let lifted = self.slot(function::PLAY_STATE_LIFTED)?;
        let manager = self.slot(function::ALERT_TEXT)?;
        let hud = self.slot(function::HUD_ALERT_TIMER)?;
        let manager_read = self.site(place::ALERT_MANAGER_READ)?;
        let manager_instance_rva = self.instance(&manager_read, ALERT_MANAGER_NAME)?;
        Ok(AlertSites {
            play_update_slot_rva: play.rva,
            play_update: self.site(place::PLAY_STATE_UPDATE)?,
            play_start_slot_rva: start.rva,
            play_start: self.site(place::PLAY_STATE_START)?,
            play_lifted_slot_rva: lifted.rva,
            play_lifted: self.site(place::PLAY_STATE_LIFTED)?,
            manager_read,
            manager_instance_rva,
            manager_vtable_rva: manager.vtable,
            alert_text: self.site(place::ALERT_TEXT)?,
            hud_vtable_rva: hud.vtable,
            save_path_pinned: self.accepted(function::START_FILL).is_ok(),
        })
    }

    pub(super) fn readout(&self) -> Result<ReadoutSites, Missing> {
        let play = self.slot(function::PLAY_STATE_GUI)?;
        // The GUI's frame and the manager's update hold the displacements the hook follows from PlayState to the HUD
        // and its hidden flag (`build::readout`); their digests pin them.
        self.accepted(function::GUI_MANAGER_UPDATE)?;
        let hud = self.slot(function::HUD_BUILD)?;
        Ok(ReadoutSites {
            play_gui_slot_rva: play.rva,
            play_gui: self.site(place::PLAY_STATE_GUI)?,
            hud_vtable_rva: hud.vtable,
            mygui: self.mygui()?,
            tick_counters_rva: self.tick_counters()?,
            // The hang check, the world tick it calls and the physics step hold the offsets from the GUI to each
            // world's physics level; their digests pin them.
            reads_level: self.accepted(function::HANG_CHECK).is_ok()
                && self.accepted(function::WORLD_TICK).is_ok()
                && self.accepted(function::PHYSICS_STEP).is_ok(),
            strips: self.strips().ok(),
        })
    }

    fn strips(&self) -> Result<StripSites, Missing> {
        let widget = self.slot(function::WIDGET_PROPERTY)?;
        Ok(StripSites {
            widget_vtable_rva: widget.vtable,
            set_colour: self.site(place::WIDGET_SET_COLOUR)?,
            set_alpha: self.site(place::WIDGET_SET_ALPHA)?,
            set_coord: self.site(place::WIDGET_SET_COORD)?,
            text_size: self.site(place::TEXTBOX_TEXT_SIZE)?,
        })
    }

    pub(super) fn menu_line(&self) -> Result<MenuLineSites, Missing> {
        let menu = self.slot(function::MAIN_MENU_UPDATE)?;
        // GuiBase's find holds the menu's root offset, TextBox's text region a widget's IntCoord offset
        // (`build::menu_line`); their digests pin them.
        self.accepted(function::MAIN_MENU_ROOT_FIND)?;
        self.accepted(function::TEXTBOX_TEXT_REGION)?;
        let widget = self.slot(function::WIDGET_PROPERTY)?;
        Ok(MenuLineSites {
            menu_update_slot_rva: menu.rva,
            menu_update: self.site(place::MAIN_MENU_UPDATE)?,
            widget_vtable_rva: widget.vtable,
            set_coord: self.site(place::WIDGET_SET_COORD)?,
            mygui: self.mygui()?,
        })
    }

    pub(super) fn mods_menu(&self) -> Result<ModsMenuSites, Missing> {
        let line = self.menu_line()?;
        Ok(ModsMenuSites {
            menu_update_slot_rva: line.menu_update_slot_rva,
            menu_update: line.menu_update,
            widget_vtable_rva: line.widget_vtable_rva,
            button_vtable_rva: self.slot(function::BUTTON_PROPERTY)?.vtable,
            image_box_vtable_rva: self.slot(function::IMAGE_BOX_PROPERTY)?.vtable,
            edit_box_vtable_rva: self.edit_box_vtable()?,
            edit_caption: self.site(place::EDIT_BOX_GET_CAPTION)?,
            set_coord: line.set_coord,
            set_colour: self.site(place::WIDGET_SET_COLOUR)?,
            set_alpha: self.site(place::WIDGET_SET_ALPHA)?,
            set_image_texture: self.site(place::IMAGE_BOX_SET_TEXTURE)?,
            base_create: self.site(place::WIDGET_BASE_CREATE)?,
            mygui: line.mygui,
        })
    }

    // The MyGUI functions the readout, the main menu's line and the MODS button share.
    pub(super) fn mygui(&self) -> Result<MyGuiSites, Missing> {
        let textbox = self.slot(function::TEXTBOX_SET_VISIBLE)?;
        Ok(MyGuiSites {
            find_widget: self.site(place::WIDGET_FIND)?,
            create_widget: self.site(place::WIDGET_CREATE)?,
            need_key_focus: self.site(place::WIDGET_KEY_FOCUS)?,
            need_mouse_focus: self.site(place::WIDGET_MOUSE_FOCUS)?,
            caption: self.site(place::CAPTION_WITH_REPLACING)?,
            textbox_vtable_rva: textbox.vtable,
            set_visible: self.site(place::TEXTBOX_SET_VISIBLE)?,
            set_font: self.site(place::TEXTBOX_SET_FONT)?,
            set_text_align: self.site(place::TEXTBOX_SET_TEXT_ALIGN)?,
            set_colour: self.site(place::TEXTBOX_SET_COLOUR)?,
            set_shadow_colour: self.site(place::TEXTBOX_SET_SHADOW_COLOUR)?,
            set_shadow: self.site(place::TEXTBOX_SET_SHADOW)?,
        })
    }

    // MyGUI's EditBox vtable: the one its getCaption's RTTI route went through.
    pub(super) fn edit_box_vtable(&self) -> Result<u32, Missing> {
        Ok(self.slot(function::EDIT_BOX_GET_CAPTION)?.vtable)
    }
}
