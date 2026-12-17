//! The performance readout and its dropdown row on the Display page. PlayState's GUI step is hooked whatever
//! `performance_readout` says, so the setting can change while the game runs; at `off` the hook costs a few loads per
//! frame, the physics levels' walk and an uncontended lock.

use std::path::Path;

use super::Game;
use crate::config::{self, Readout};
use crate::hooks::readout::{self, row};
use crate::log;
use crate::module::Pinned;

/// Hooks the readout in `mode` and adds its row, whose clicks save the mode in `ini`. Logs whether each went in and
/// returns whether the readout did.
pub fn install(pinned: &Pinned, game: &Game, mode: Readout, ini: &Path) -> bool {
    let installed = game
        .places
        .readout
        .as_ref()
        .map_err(super::missing_reason)
        .and_then(|sites| {
            // SAFETY: discovery found the sites in the loaded exe.
            unsafe { readout::install(pinned, &game.image, sites, mode) }
                .map_err(|error| error.to_string())
        });
    log::line(&match &installed {
        Ok(()) => format!(
            "performance readout: {} (performance_readout in {})",
            mode.name(),
            config::FILE_NAME
        ),
        Err(why) => format!(
            "performance readout: none, {why}; performance_readout in {} does nothing",
            config::FILE_NAME
        ),
    });
    if installed.is_ok()
        && let Ok(sites) = &game.places.readout
        && let Some(line) = left_out_line(sites.strips.is_some(), sites.reads_level)
    {
        log::line(&line);
    }
    // A row with no readout behind it would switch nothing.
    if installed.is_ok() {
        log::line(&match install_row(pinned, game, ini) {
            Ok(()) => ROW_LINE.to_owned(),
            Err(why) => no_row_line(&why),
        });
    }
    installed.is_ok()
}

fn install_row(pinned: &Pinned, game: &Game, ini: &Path) -> Result<(), String> {
    game.early_for("the Display page's code")?;
    let page = game
        .places
        .display_page
        .as_ref()
        .map_err(super::missing_reason)?;
    let sites = game
        .places
        .readout_row
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery found the page's and the row's sites in the loaded exe before anything was patched, and the
    // load is early, so no page is built yet.
    unsafe { row::install(pinned, &game.image, page, sites, ini.to_path_buf()) }
        .map_err(|error| error.to_string())
}

const ROW_LINE: &str =
    "performance readout: its dropdown row goes on the Display page, under the game's";

/// The line saying what Detailed has to leave out when discovery rejected a function its strips or the physics level
/// rely on. None when both are there.
fn left_out_line(strips: bool, level: bool) -> Option<String> {
    let parts = match (strips, level) {
        (true, true) => return None,
        (false, true) => "its strips",
        (true, false) => "the physics level",
        (false, false) => "its strips and the physics level",
    };
    Some(format!(
        "performance readout: Detailed shows its lines without {parts}, as discovery did not accept a function it \
         rests on"
    ))
}

fn no_row_line(why: &str) -> String {
    format!(
        "performance readout: no row on the Display page, {why}; performance_readout in {} still sets it",
        config::FILE_NAME
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_left_out_says_why_and_that_the_ini_still_sets_the_readout() {
        assert_eq!(
            no_row_line("it patches the Display page's code, which a late load cannot do"),
            "performance readout: no row on the Display page, it patches the Display page's code, which a late \
             load cannot do; performance_readout in retrofit.ini still sets it"
        );
    }

    #[test]
    fn a_part_of_detailed_left_out_is_said_and_none_left_out_says_nothing() {
        assert_eq!(left_out_line(true, true), None);
        let said = |strips, level| left_out_line(strips, level).expect("a part left out");
        assert!(said(false, true).contains("without its strips, as"));
        assert!(said(true, false).contains("without the physics level, as"));
        assert_eq!(
            said(false, false),
            "performance readout: Detailed shows its lines without its strips and the physics level, as discovery \
             did not accept a function it rests on"
        );
    }

    #[test]
    fn the_test_binary_has_no_readout_so_it_adds_no_row() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        let ((), lines) = log::capture::lines(|| {
            install(
                &pinned,
                &super::super::test_game(),
                Readout::Simple,
                Path::new(config::FILE_NAME),
            );
        });
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].starts_with("performance readout: none, "),
            "{lines:?}"
        );
    }
}
