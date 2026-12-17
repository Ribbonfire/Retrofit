//! The Outfit part (`features::Part::Outfit`): character menu changes and community skins, each logged as it goes in.

mod backpack_none;
mod character_menu;
mod pieces;
mod quarantine;
mod skins;
mod skins_row;

use std::path::Path;

#[cfg(test)]
use super::test_game;
use super::{Game, missing_reason};
use crate::config::{self, Config};
use crate::hooks::outfit::pieces as hooks;
use crate::log;
use crate::module::Pinned;

/// Installs the outfit changes, each under its own ini key. `modules_dir` is `DLLModules`, which holds Retrofit's
/// folder; `ini` is the file the skins row saves to.
pub fn install(pinned: &Pinned, game: &Game, config: &Config, modules_dir: &Path, ini: &Path) {
    backpack_none::install(game, config.backpack_none);
    character_menu::install(pinned, game, config.gender_toggle);
    hooks::init_skins(config.community_skins);
    if let Some(line) = skins_line(config.community_skins) {
        log::line(&line);
    }
    // Without the hook on characters read from the save or the network, the row would switch nothing.
    if pieces::install(pinned, game, modules_dir, config.seen_skins) {
        skins_row::install(pinned, game, ini);
    }
}

/// The startup log line for the community skins; none while they are shown.
fn skins_line(shown: bool) -> Option<String> {
    (!shown).then(|| {
        format!(
            "community skins: plain (community_skins=0 in {}), every character read from the save or another player wears the vanilla items under them",
            config::FILE_NAME
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_skins_are_said_and_shown_ones_are_not() {
        assert_eq!(
            skins_line(false).as_deref(),
            Some(
                "community skins: plain (community_skins=0 in retrofit.ini), every character read from the save or another player wears the vanilla items under them"
            )
        );
        assert_eq!(skins_line(true), None);
    }
}
