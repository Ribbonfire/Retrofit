//! The community skins' On/Off row on the Display page.

use std::path::Path;

use super::{Game, missing_reason};
use crate::config;
use crate::hooks::option_rows::{display, on_off};
use crate::hooks::outfit::skins_row::SkinsRow;
use crate::log;
use crate::module::Pinned;

/// Adds the row, whose clicks save the switch in `ini`.
pub fn install(pinned: &Pinned, game: &Game, ini: &Path) {
    log::line(&match install_row(pinned, game, ini) {
        Ok(()) => ROW_LINE.to_owned(),
        Err(why) => no_row_line(&why),
    });
}

fn install_row(pinned: &Pinned, game: &Game, ini: &Path) -> Result<(), String> {
    game.early_for("the Display page's code")?;
    let page = game.places.display_page.as_ref().map_err(missing_reason)?;
    let sites = game.places.on_off_row.as_ref().map_err(missing_reason)?;
    // SAFETY: discovery found the page's and the row's sites in the loaded exe before anything was patched, and the
    // load is early, so no page is built yet.
    unsafe {
        on_off::install::<SkinsRow>(&game.image, sites, ini.to_path_buf(), |row, add| {
            display::add_row(pinned, &game.image, page, row, add)
        })
    }
    .map_err(|error| error.to_string())
}

const ROW_LINE: &str = "community skins: their On/Off row goes last on the Display page";

fn no_row_line(why: &str) -> String {
    format!(
        "community skins: no row on the Display page, {why}; the MODS panel and community_skins in {} still set them",
        config::FILE_NAME
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_left_out_says_why_and_what_still_sets_the_skins() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        let ((), lines) = log::capture::lines(|| {
            install(
                &pinned,
                &super::super::test_game(),
                Path::new(config::FILE_NAME),
            );
        });
        assert!(
            matches!(&lines[..], [line] if line.starts_with("community skins: no row on the Display page, ")
                && line.ends_with("; the MODS panel and community_skins in retrofit.ini still set them")),
            "{lines:?}"
        );
    }
}
