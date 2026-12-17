//! The game's own alert line in a world, the short text a script shows with `sm.gui.displayAlertText`. Retrofit uses
//! it to report a downloaded update while the player is in a world (`hooks::alert`). PlayState's start and its
//! lifted-screen handler tell when the world's loading screen is up.

use super::Site;

/// PlayState's per-frame update `(this, dt)`, which runs on the main thread while a world is played and never in the
/// menu, the loading screen's seconds included. Discovery's route reads it; the hook takes the slot discovery found.
#[cfg(test)]
pub const PLAY_STATE_UPDATE_SLOT: u32 = 10;
/// PlayState's start `(this)`: Contraption's state switch calls it as it logs "Start state: Game", before the world
/// loads behind the loading screen.
#[cfg(test)]
pub const PLAY_STATE_START_SLOT: u32 = 18;
/// PlayState's handler of the lifted loading screen `(this)`: the main loop calls it once, as it hides the screen, and
/// it runs the scripts' `client_onLoadingScreenLifted`.
#[cfg(test)]
pub const PLAY_STATE_LIFTED_SLOT: u32 = 13;
/// InGameGuiManager's alert `(this, &text, seconds, via_callback)`: puts the text in the HUD's one alert line.
pub const ALERT_TEXT_SLOT: u32 = 17;
/// HudGui2's timer step `(this, dt)`, which counts the alert's seconds down to zero.
#[cfg(test)]
pub const HUD_ALERT_TIMER_SLOT: u32 = 8;

/// In the manager, the shared pointer to its HudGui2: the alert reads it (`mov rbx, [rcx + 0x20]`) without a null
/// check, so the hook checks it first. Both offsets are fixed by the digests of the alert and the timer step.
pub const MANAGER_HUD_OFFSET: usize = 0x20;
/// In the HudGui2, the alert's seconds left as an f32: zero once the line has faded out.
pub const HUD_ALERT_SECONDS_OFFSET: usize = 0x19c;

#[derive(Debug, PartialEq, Eq)]
pub struct AlertSites {
    /// PlayState's update, start and lifted slots, which the hook takes.
    pub play_update_slot_rva: u32,
    /// The function the slot holds, which the hook calls first.
    pub play_update: Site,
    pub play_start_slot_rva: u32,
    pub play_start: Site,
    pub play_lifted_slot_rva: u32,
    pub play_lifted: Site,
    /// In GameInstance's update, which the PlayState update calls, `mov rax, [rip + disp32]`: the read of
    /// `g_contraptionInGameGuiManager`.
    pub manager_read: Site,
    /// What the read points at: the manager's one instance, null outside a world.
    pub manager_instance_rva: u32,
    /// InGameGuiManager's vtable, which the instance's first qword must be, and its alert.
    pub manager_vtable_rva: u32,
    pub alert_text: Site,
    /// HudGui2's vtable, which the manager's HUD must have.
    pub hud_vtable_rva: u32,
    /// Whether discovery accepted the start info's fill, whose body pins where the start info keeps the save's path
    /// (`build::editor_play::state::SAVE_PATH`): PlayState's start reads it only then.
    pub save_path_pinned: bool,
}

impl AlertSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 5] {
        [
            ("PlayState update", &self.play_update),
            ("PlayState start", &self.play_start),
            ("PlayState lifted", &self.play_lifted),
            ("InGameGuiManager instance read", &self.manager_read),
            ("alert text", &self.alert_text),
        ]
    }
}
