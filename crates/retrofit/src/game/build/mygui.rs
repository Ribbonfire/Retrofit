//! The exe's own MyGUI (3.4.2, statically linked): the functions Retrofit finds, makes and writes its text boxes with,
//! in the HUD (the readout) and in the main menu (its line). Retrofit calls them directly rather than through the
//! game's code, so the main menu depends on nothing of the HUD's.

use super::Site;

/// `setVisible(bool)`, a slot of every MyGUI widget's vtable; a window's click hides its widgets through it.
pub const WIDGET_SET_VISIBLE_SLOT: u32 = 3;
/// `setEnabled(bool)`, two slots after it: a disabled widget, and every widget under it, takes its skin's "disabled"
/// state and no mouse. Widget, Button and TextBox share the one function.
#[cfg(test)]
pub const WIDGET_SET_ENABLED_SLOT: u32 = 5;
/// MyGUI's TextBox slots: the text setters in MyGUI 3.4.2's declaration order (the game
/// calls 19 and 25 through these slots itself). EditBox, which derives from TextBox, overrides the font's and the
/// alignment's to put them on its text, so the New World window's boxes call those two through EditBox's vtable.
pub const TEXTBOX_SET_FONT_SLOT: u32 = 19;
pub const TEXTBOX_SET_TEXT_ALIGN_SLOT: u32 = 22;
#[cfg(test)]
pub const TEXTBOX_SET_COLOUR_SLOT: u32 = 23;
#[cfg(test)]
pub const TEXTBOX_SET_SHADOW_COLOUR_SLOT: u32 = 24;
#[cfg(test)]
pub const TEXTBOX_SET_SHADOW_SLOT: u32 = 25;

/// In a MyGUI widget, its `WidgetInput` base, which the focus setters take.
pub const WIDGET_INPUT_OFFSET: usize = 0x70;

#[derive(Debug, PartialEq, Eq)]
pub struct MyGuiSites {
    /// `Widget::findWidget(this, const std::string&)`.
    pub find_widget: Site,
    /// `Widget::createWidgetT(this, type, skin, const IntCoord&, Align, name)`.
    pub create_widget: Site,
    /// `WidgetInput::setNeedKeyFocus(this, bool)` and `setNeedMouseFocus(this, bool)`.
    pub need_key_focus: Site,
    pub need_mouse_focus: Site,
    /// `TextBox::setCaptionWithReplacing(this, const std::string&)`.
    pub caption: Site,
    /// TextBox's vtable, which a widget made as a "TextBox" must have, and the functions its slots hold.
    pub textbox_vtable_rva: u32,
    pub set_visible: Site,
    pub set_font: Site,
    pub set_text_align: Site,
    pub set_colour: Site,
    pub set_shadow_colour: Site,
    pub set_shadow: Site,
}

impl MyGuiSites {
    #[cfg(test)]
    pub fn none() -> Self {
        let site = || Site {
            rva: 0,
            bytes: Vec::new(),
        };
        Self {
            find_widget: site(),
            create_widget: site(),
            need_key_focus: site(),
            need_mouse_focus: site(),
            caption: site(),
            textbox_vtable_rva: 0,
            set_visible: site(),
            set_font: site(),
            set_text_align: site(),
            set_colour: site(),
            set_shadow_colour: site(),
            set_shadow: site(),
        }
    }

    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 11] {
        [
            ("widget find", &self.find_widget),
            ("widget create", &self.create_widget),
            ("widget key focus", &self.need_key_focus),
            ("widget mouse focus", &self.need_mouse_focus),
            ("caption with replacing", &self.caption),
            ("TextBox set visible", &self.set_visible),
            ("TextBox set font", &self.set_font),
            ("TextBox set text align", &self.set_text_align),
            ("TextBox set colour", &self.set_colour),
            ("TextBox set shadow colour", &self.set_shadow_colour),
            ("TextBox set shadow", &self.set_shadow),
        ]
    }
}
