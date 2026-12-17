//! Play from the Tile Builder. It reuses the world editor's Play (its toolbar functions, its start and its way back),
//! so it goes in only with that. It is not a speed-up, so `-noretrofitspeedup` leaves it in.

use std::path::Path;

use super::Game;
use super::tile_builder;
use crate::config;
use crate::hooks::maps::editor_play;
use crate::hooks::maps::tile_builder::Listener;
use crate::log;

/// Puts the Play button on the Tile Builder's toolbar when `wanted`, the world editor's Play is in and the game reads
/// Retrofit's folder (`editor_play` is what that install returned). The service world goes into `folder`
/// (`DLLModules\Retrofit`).
pub fn install(game: &Game, wanted: bool, editor_play: Option<bool>, folder: &Path) {
    log::line(&match (wanted, editor_play) {
        (false, _) => format!(
            "tile play: off (tile_play=0 in {}); the Tile Builder has no Play button",
            config::FILE_NAME
        ),
        (true, None) => "tile play: none, the world editor's Play is not in, whose parts it takes; the Tile Builder \
                         has no Play button"
            .to_owned(),
        (true, Some(false)) => "tile play: none, the game is not to read Retrofit's folder (the world editor's Play \
                                has the game's icon), where the tile's world goes; the Tile Builder has no Play button"
            .to_owned(),
        (true, Some(true)) => match install_hook(game, folder) {
            Ok(()) => "tile play: on, the Tile Builder's Play button saves the tile and plays it"
                .to_owned(),
            Err(why) => format!("tile play: none, {why}; the Tile Builder has no Play button"),
        },
    });
}

fn install_hook(game: &Game, folder: &Path) -> Result<(), String> {
    let sites = game
        .places
        .tile_editor
        .as_ref()
        .map_err(super::missing_reason)?
        .play
        .as_ref()
        .map_err(super::missing_reason)?;
    // The frame listener first: it starts the game, so a button without it would do nothing.
    tile_builder::listen(game, Listener::TilePlay)?;
    // SAFETY: discovery found the sites in the loaded exe; the world editor's Play is in, and the load is early, so
    // the game's threads do not run yet.
    unsafe { editor_play::install_tile(&game.image, sites, folder) }
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(wanted: bool, editor_play: Option<bool>) -> Vec<String> {
        let ((), lines) = log::capture::lines(|| {
            install(
                &super::super::test_game(),
                wanted,
                editor_play,
                &std::env::temp_dir(),
            )
        });
        lines
    }

    #[test]
    fn the_test_binary_has_no_tile_builder_so_it_says_none_and_why() {
        let lines = lines(true, Some(true));
        assert!(
            matches!(&lines[..], [line] if line.starts_with("tile play: none, ")
                && line.ends_with("; the Tile Builder has no Play button")),
            "{lines:?}"
        );
    }

    #[test]
    fn switched_off_it_touches_nothing_and_names_the_key() {
        assert_eq!(
            lines(false, Some(true)),
            ["tile play: off (tile_play=0 in retrofit.ini); the Tile Builder has no Play button"]
        );
    }

    #[test]
    fn without_the_world_editors_play_it_is_not_in_and_says_why() {
        assert_eq!(
            lines(true, None),
            [
                "tile play: none, the world editor's Play is not in, whose parts it takes; the Tile Builder has no Play \
                 button"
            ]
        );
    }

    #[test]
    fn without_retrofits_folder_for_its_world_it_is_not_in_and_says_why() {
        assert_eq!(
            lines(true, Some(false)),
            [
                "tile play: none, the game is not to read Retrofit's folder (the world editor's Play has the game's \
                 icon), where the tile's world goes; the Tile Builder has no Play button"
            ]
        );
    }
}
