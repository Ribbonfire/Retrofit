//! The hook on the character menu's update slot. It carries the gender toggle, which selects the character's own
//! gender among the menu's Male and Female buttons, and redresses the main menu's character when the community skins
//! switch changes. Neither is a speed-up, so `-noretrofitspeedup` leaves both in.

use super::Game;
use crate::config;
use crate::hooks::outfit::character_menu;
use crate::log;
use crate::module::Pinned;

/// Hooks the slot, with the gender toggle when `gender_toggle`.
pub fn install(pinned: &Pinned, game: &Game, gender_toggle: bool) {
    let installed = game
        .places
        .gender_toggle
        .as_ref()
        .map_err(super::missing_reason)
        .and_then(|sites| {
            // SAFETY: discovery found the sites in the loaded exe. The game runs the menu's update on its main
            // thread, and the slot is swapped in one atomic step.
            unsafe { character_menu::install(pinned, &game.image, sites, gender_toggle) }
                .map_err(|error| error.to_string())
        });
    log::line(&toggle_line(&installed, gender_toggle));
    log::line(&match installed {
        Ok(()) => "character menu: on, the community skins' switch dresses the main menu's character again at once"
            .to_owned(),
        Err(why) => format!("character menu: none, {why}"),
    });
}

fn toggle_line(installed: &Result<(), String>, wanted: bool) -> String {
    match installed {
        _ if !wanted => format!(
            "gender toggle: off (gender_toggle=0 in {})",
            config::FILE_NAME
        ),
        Ok(()) => {
            "gender toggle: on, the character menu selects the character's own gender".to_owned()
        }
        Err(why) => format!("gender toggle: none, {why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(gender_toggle: bool) -> Vec<String> {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        log::capture::lines(|| install(&pinned, &super::super::test_game(), gender_toggle)).1
    }

    #[test]
    fn the_test_binary_has_no_character_menu_so_both_lines_say_none_and_why() {
        let lines = lines(true);
        assert!(
            matches!(&lines[..], [toggle, menu] if toggle.starts_with("gender toggle: none, ")
                && menu.starts_with("character menu: none, ")),
            "{lines:?}"
        );
    }

    #[test]
    fn a_toggle_switched_off_names_its_key_and_leaves_the_skins_switch_its_slot() {
        let lines = lines(false);
        assert!(
            matches!(&lines[..], [toggle, menu]
                if toggle == "gender toggle: off (gender_toggle=0 in retrofit.ini)"
                && menu.starts_with("character menu: none, ")),
            "{lines:?}"
        );
        assert!(toggle_line(&Ok(()), true).starts_with("gender toggle: on, "));
    }
}
