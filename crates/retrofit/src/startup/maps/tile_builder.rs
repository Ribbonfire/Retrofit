//! The Tile Builder's tile sizes and its camera's far plane. They are not speed-ups, so `-noretrofitspeedup` leaves
//! them in.

use super::Game;
use crate::config;
use crate::game::build::NewTileSites;
use crate::hooks::maps::tile_builder::{self, Listener};
use crate::log;

/// Installs the New Tile window's sizes and the far plane when `wanted`.
pub fn install(game: &Game, wanted: bool) {
    if !wanted {
        log::line(&format!(
            "tile builder: off (tile_builder=0 in {}); the Tile Builder is as the game ships it",
            config::FILE_NAME
        ));
        return;
    }
    if let Err(why) = game.early_for("the game's code") {
        log::line(&format!(
            "tile builder: none, {why}; the Tile Builder is as the game ships it"
        ));
        return;
    }
    let sites = match &game.places.tile_editor {
        Ok(sites) => sites,
        Err(missing) => {
            log::line(&format!(
                "tile builder: none, {}; the Tile Builder is as the game ships it",
                super::missing_reason(missing)
            ));
            return;
        }
    };
    // The frame listener first: a refused Create reopens the window from there, so the size row needs it.
    if let Err(why) = listen(game, Listener::TileBuilder) {
        log::line(&format!(
            "tile builder: none, {why}; the Tile Builder is as the game ships it"
        ));
        return;
    }
    log::line(&match &sites.new_tile {
        Ok(new_tile) => sizes(game, new_tile),
        Err(missing) => format!(
            "tile builder: the New Tile window keeps the game's sizes only, {}",
            super::missing_reason(missing)
        ),
    });
    log::line("tile builder: the camera sees the whole of a tile past the game's 1500 m");
}

// The New Tile window's labels and size row. Returns the log line.
fn sizes(game: &Game, sites: &NewTileSites) -> String {
    // SAFETY: discovery found the sites in the loaded exe; the load is early, so the game's threads do not run yet.
    match unsafe { tile_builder::install_new_tile(&game.image, sites) } {
        Ok(()) => {
            "tile builder: the New Tile window names its sizes and takes a square side of 1 to 64 cells, its two fields mirrored"
                .to_owned()
        }
        Err(error) => {
            format!("tile builder: the New Tile window keeps the game's sizes only, {error}")
        }
    }
}

/// Hands the Tile Builder's frames to `listener` through the TileEditorState slot discovery found.
pub fn listen(game: &Game, listener: Listener) -> Result<(), String> {
    let sites = game
        .places
        .tile_editor
        .as_ref()
        .map_err(super::missing_reason)?;
    let address = |rva: u32| {
        game.image
            .place(rva)
            .ok_or_else(|| "its slot lies outside the game's exe (a Retrofit bug)".to_owned())
    };
    // SAFETY: discovery found the slot in TileEditorState's vtable, still holding the game's function; the load is
    // early, so the game loop does not call it yet.
    unsafe {
        tile_builder::listen(
            address(sites.slot.slot_rva)?,
            address(sites.slot.next.rva)?,
            listener,
        )
    }
    .map_err(|error| format!("its slot: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_test_binary_has_no_tile_builder_so_it_says_none_and_why() {
        let ((), lines) = log::capture::lines(|| install(&super::super::test_game(), true));
        assert!(
            matches!(&lines[..], [line] if line.starts_with("tile builder: none, ")
                && line.ends_with("; the Tile Builder is as the game ships it")),
            "{lines:?}"
        );
    }

    #[test]
    fn switched_off_it_touches_nothing_and_names_the_key() {
        let ((), lines) = log::capture::lines(|| install(&super::super::test_game(), false));
        assert_eq!(
            lines,
            [
                "tile builder: off (tile_builder=0 in retrofit.ini); the Tile Builder is as the game ships it"
            ]
        );
    }
}
