//! The game's own OK and YES/NO popups and the main menu's update, from which Retrofit shows its notices
//! (`hooks::popup`).

use super::Site;

/// MainMenuRootGui's `update(this, dt)`: the main menu's per-frame update, where the game shows its own Welcome popup.
/// Discovery's route reads it; the hook takes the slot discovery found.
#[cfg(test)]
pub const MAIN_MENU_UPDATE_SLOT: u32 = 8;
/// PopUpManager's `ok(this, &title, &message, force_dynamic, &on_ok)`: one OK popup, queued and shown by the game.
pub const OK_POPUP_SLOT: u32 = 8;
/// PopUpManager's `yes_no(this, &title, &message, &on_yes, &on_no)`: PopUp_YN.layout, as the options pages ask
/// "Restore all audio settings to default values?" with it.
pub const YES_NO_POPUP_SLOT: u32 = 9;

#[derive(Debug, PartialEq, Eq)]
pub struct PopupSites {
    /// MainMenuRootGui's update slot, which the hook takes.
    pub menu_update_slot_rva: u32,
    /// The function the slot holds, which the hook calls first.
    pub menu_update: Site,
    /// In the update, `mov rsi, [rip + disp32]`: the read of `PopUpManager::ms_pInstance` before the Welcome popup.
    pub manager_read: Site,
    /// What the read points at: the manager's one instance, null until the game makes it.
    pub manager_instance_rva: u32,
    /// PopUpManager's vtable, which the instance's first qword must be, and its OK popup.
    pub manager_vtable_rva: u32,
    pub ok_popup: Site,
    /// The YES/NO popup, with which a notice offers Retrofit's page; without it that notice shows with OK alone.
    pub yes_no_popup: Option<Site>,
}

impl PopupSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> Vec<(&'static str, &Site)> {
        let mut sites = vec![
            ("main menu update", &self.menu_update),
            ("PopUpManager instance read", &self.manager_read),
            ("OK popup", &self.ok_popup),
        ];
        sites.extend(
            self.yes_no_popup
                .as_ref()
                .map(|site| ("Yes/No popup", site)),
        );
        sites
    }
}
