//! The physics level: stubs at the game's two drop sites, the level the ini asks for, then the On/Off row on the
//! Gameplay page, each logged. Without both stubs the game's own rule decides, as it does without Retrofit, and no row
//! is added.

use std::path::Path;

use super::{Game, watch};
use crate::config::{self, PhysicsLevel};
use crate::crash::Generated;
use crate::hooks::option_rows::{gameplay, on_off};
use crate::hooks::physics_level::row::LevelRow;
use crate::hooks::physics_level::{self, InstallError};
use crate::log;
use crate::module::Pinned;

/// Installs the drop stubs, applies the `requested` level and adds the row, whose clicks save the level in `ini`.
/// Returns true once both stubs are in.
pub fn install(pinned: &Pinned, game: &Game, requested: PhysicsLevel, ini: &Path) -> bool {
    match install_stubs(pinned, game) {
        Ok(()) => {
            physics_level::set_kept(requested == PhysicsLevel::Keep);
            log::line(on_line(requested));
            log::line(&match install_row(pinned, game, ini) {
                Ok(()) => ROW_LINE.to_owned(),
                Err(why) => no_row_line(&why),
            });
            true
        }
        Err(why) => {
            log::line(&off_line(&why, requested));
            false
        }
    }
}

fn install_stubs(pinned: &Pinned, game: &Game) -> Result<(), String> {
    game.early_for("the physics step's and the game tick's code")?;
    let sites = game
        .places
        .level_hold
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery found both drop sites in the loaded exe before anything was patched, and the load is early,
    // so no world is loaded and neither site runs yet.
    match unsafe { physics_level::install(pinned, &game.image, sites) } {
        Ok(stubs) => {
            watch(Generated::WorldSwitchStub, stubs.world);
            watch(Generated::SettingCheckStub, stubs.setting);
            Ok(())
        }
        Err(error) => {
            if let InstallError::SettingAlone(_, world) = &error {
                watch(Generated::WorldSwitchStub, world.clone());
            }
            Err(error.to_string())
        }
    }
}

// Only after both stubs: the row's clicks keep or free the level through them, and their install proved the load
// early.
fn install_row(pinned: &Pinned, game: &Game, ini: &Path) -> Result<(), String> {
    let page = game
        .places
        .page_rows
        .as_ref()
        .map_err(super::missing_reason)?;
    let sites = game
        .places
        .on_off_row
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery found the page's and the row's sites in the loaded exe before anything was patched, and the
    // load is early (the stubs went in), so no page is built yet.
    unsafe {
        on_off::install::<LevelRow>(&game.image, sites, ini.to_path_buf(), |row, add| {
            gameplay::add_row(pinned, &game.image, page, row, add)
        })
    }
    .map_err(|error| error.to_string())
}

const ROW_LINE: &str =
    "physics level: its On/Off row goes under Physics Quality on the Gameplay page";

fn no_row_line(why: &str) -> String {
    format!(
        "physics level: no row on the Gameplay page, {why}; physics_level in {} still sets it",
        config::FILE_NAME
    )
}

fn on_line(level: PhysicsLevel) -> &'static str {
    match level {
        PhysicsLevel::Keep => {
            "physics level: keep; a step that hangs at Advanced or Advanced (Fast) leaves the world and the setting \
             where they are (the game's own drop to Smart or Smart (Fast), \"Physics hung!\", is held)"
        }
        PhysicsLevel::Auto => {
            "physics level: auto; the game's own rule drops Advanced to Smart and Advanced (Fast) to Smart (Fast) when \
             a step hangs (\"Physics hung!\"), each drop counted"
        }
    }
}

fn off_line(why: &str, requested: PhysicsLevel) -> String {
    let consequence = match requested {
        PhysicsLevel::Keep => {
            "physics_level=keep cannot hold Advanced, the game's own rule decides"
        }
        PhysicsLevel::Auto => "the game's own rule decides",
    };
    format!("physics level: off, {why}; {consequence}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_left_out_says_why_and_that_the_ini_still_sets_the_level() {
        assert_eq!(
            no_row_line("the physics row's push call: the call already reaches 0x1000"),
            "physics level: no row on the Gameplay page, the physics row's push call: the call already reaches \
             0x1000; physics_level in retrofit.ini still sets it"
        );
    }

    #[test]
    fn a_level_left_to_the_game_says_why_and_whether_keep_was_asked() {
        assert_eq!(
            off_line(
                "the exe has no readable function table (.pdata)",
                PhysicsLevel::Keep
            ),
            "physics level: off, the exe has no readable function table (.pdata); physics_level=keep cannot hold \
             Advanced, the game's own rule decides"
        );
        assert!(off_line("x", PhysicsLevel::Auto).ends_with("; the game's own rule decides"));
    }

    #[test]
    fn the_test_binary_has_no_drop_sites_so_the_level_stays_the_games() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        let (installed, lines) = log::capture::lines(|| {
            install(
                &pinned,
                &super::super::test_game(),
                PhysicsLevel::Keep,
                Path::new(config::FILE_NAME),
            )
        });
        assert!(!installed);
        assert!(!physics_level::is_kept());
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].starts_with("physics level: off, "), "{lines:?}");
    }
}
