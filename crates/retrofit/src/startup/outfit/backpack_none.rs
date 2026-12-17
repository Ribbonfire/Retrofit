//! A "None" tile in the character menu's Backpack grid. It is not a speed-up, so `-noretrofitspeedup` leaves it in.

use super::Game;
use crate::config;
use crate::hooks::outfit::backpack_none;
use crate::log;

/// Gives the Backpack grid its "None" tile when `wanted`.
pub fn install(game: &Game, wanted: bool) {
    if !wanted {
        log::line(&format!(
            "backpack none: off (backpack_none=0 in {})",
            config::FILE_NAME
        ));
        return;
    }
    let installed = game
        .places
        .backpack_none
        .as_ref()
        .map_err(super::missing_reason)
        .and_then(|sites| {
            // SAFETY: discovery found the site in the loaded exe.
            unsafe { backpack_none::install(&game.image, sites) }.map_err(|error| error.to_string())
        });
    log::line(&match installed {
        Ok(()) => {
            "backpack none: on, the character menu's Backpack grid has a None tile".to_owned()
        }
        Err(why) => format!("backpack none: none, {why}"),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_test_binary_has_no_item_list_so_it_says_none_and_why() {
        let ((), lines) = log::capture::lines(|| install(&super::super::test_game(), true));
        assert!(
            matches!(&lines[..], [line] if line.starts_with("backpack none: none, ")),
            "{lines:?}"
        );
    }

    #[test]
    fn switched_off_it_touches_nothing_and_names_the_key() {
        let ((), lines) = log::capture::lines(|| install(&super::super::test_game(), false));
        assert_eq!(
            lines,
            ["backpack none: off (backpack_none=0 in retrofit.ini)"]
        );
    }
}
