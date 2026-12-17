//! Play from the world editor. It is not a speed-up, so `-noretrofitspeedup` leaves it in.

use std::ffi::CString;
use std::path::Path;

use super::Game;
use super::tile_builder;
use crate::config;
use crate::game::build::EditorPlaySites;
use crate::hooks::game_popup::GamePopup;
use crate::hooks::maps::editor_play::{self, icon};
use crate::hooks::maps::smrtx_view;
use crate::hooks::maps::tile_builder::Listener;
use crate::log;

/// Puts the Play button on the world editor's toolbar when `wanted`, writing its icon into `folder`
/// (`DLLModules\Retrofit`). Returns None when the button is not in, else whether the game reads Retrofit's folder.
pub fn install(game: &Game, wanted: bool, folder: &Path) -> Option<bool> {
    if !wanted {
        log::line(&format!(
            "editor play: off (editor_play=0 in {}); the world editor has no Play button, and under SM RTX the \
             editors keep its empty sky (F9 shows the game's picture)",
            config::FILE_NAME
        ));
        return None;
    }
    let installed = install_hook(game, folder);
    log::line(&match &installed {
        Ok((None, _)) => ON_LINE.to_owned(),
        Ok((Some(why), _)) => format!(
            "{ON_LINE}; the player starts where the game puts a new one, not under the camera: {why}"
        ),
        Err(why) => format!("editor play: none, {why}; the world editor has no Play button"),
    });
    let (_, folder) = installed.ok()?;
    log::line(&smrtx(game));
    Some(folder)
}

const ON_LINE: &str =
    "editor play: on, the world editor's Play button saves the world and plays it from the camera";

// SM RTX path-traces no editor scene, so an editor shows only its empty sky. Hooks on the World Builder's slot (the
// one editor play swaps) and the Tile Editor's ask SM RTX for the game's own picture while either editor is open.
fn smrtx(game: &Game) -> String {
    let installed = std::env::current_exe()
        .map_err(|error| format!("the exe's path: {error}"))
        .and_then(|exe| smrtx_view::install(&exe).map_err(|error| error.to_string()));
    match installed {
        Ok(smrtx_view::Outcome::Absent) => "world editor under SM RTX: no SM RTX".to_owned(),
        Ok(smrtx_view::Outcome::On) => match tile_builder::listen(game, Listener::SmRtx) {
            Ok(()) => "world editor under SM RTX: on, SM RTX shows the game's own picture while the world editor or \
                       the tile editor is open"
                .to_owned(),
            Err(why) => format!(
                "world editor under SM RTX: on, SM RTX shows the game's own picture while the world editor is open; \
                 not in the tile editor, {why} (F9 there shows it)"
            ),
        },
        Err(why) => format!(
            "world editor under SM RTX: none, {why}; F9 in the world editor shows the game's own picture"
        ),
    }
}

// Ok holds why the spawn under the camera did not go in (None when it did) and whether the game reads Retrofit's
// folder.
fn install_hook(game: &Game, folder: &Path) -> Result<(Option<String>, bool), String> {
    game.early_for("the editor's build and the game's binding tables")?;
    let sites = game
        .places
        .editor_play
        .as_ref()
        .map_err(super::missing_reason)?;
    let icon_folder = icon_folder(sites, folder)
        .inspect_err(|why| {
            log::line(&format!(
                "editor play: the Play button has the game's own play icon: {why}"
            ))
        })
        .ok();
    let popup = popup(game)
        .inspect_err(|why| {
            log::line(&format!(
                "editor play: why Play starts nothing is said in this log alone: {why}"
            ))
        })
        .ok();
    // SAFETY: discovery found the sites in the loaded exe; the load is early, so the game's threads do not run yet.
    let installed = unsafe { editor_play::install(&game.image, sites, icon_folder, popup) }
        .map_err(|error| error.to_string())?;
    Ok((
        installed.spawn.err().map(|error| error.to_string()),
        installed.folder,
    ))
}

// The game's own OK popup, used to tell the player why Play started nothing.
fn popup(game: &Game) -> Result<GamePopup, String> {
    let sites = game.places.popup.as_ref().map_err(super::missing_reason)?;
    GamePopup::at(&game.image, sites).map_err(|error| error.to_string())
}

// Writes the Play icon and returns the folder to register. Nothing is written unless discovery found the game's
// folder registration.
fn icon_folder(sites: &EditorPlaySites, folder: &Path) -> Result<CString, String> {
    if let Err(missing) = &sites.icon_folder {
        return Err(format!(
            "the game's folder registration is not found, {}",
            super::missing_reason(missing)
        ));
    }
    icon::write(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_test_binary_has_no_world_editor_so_it_says_none_and_why() {
        let (installed, lines) = log::capture::lines(|| {
            install(&super::super::test_game(), true, &std::env::temp_dir())
        });
        assert!(
            matches!(&lines[..], [line] if line.starts_with("editor play: none, ")
                && line.ends_with("; the world editor has no Play button")),
            "{lines:?}"
        );
        assert_eq!(installed, None);
    }

    #[test]
    fn switched_off_it_touches_nothing_and_names_the_key() {
        let (installed, lines) = log::capture::lines(|| {
            install(&super::super::test_game(), false, &std::env::temp_dir())
        });
        assert_eq!(
            lines,
            [
                "editor play: off (editor_play=0 in retrofit.ini); the world editor has no Play button, and under \
                 SM RTX the editors keep its empty sky (F9 shows the game's picture)"
            ]
        );
        assert_eq!(installed, None);
    }
}
