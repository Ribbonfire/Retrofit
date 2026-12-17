//! Big maps: larger worlds in the world editor, and ground streamed around the player in a big World Builder world.
//! They are not speed-ups, so `-noretrofitspeedup` leaves them in.

use super::{Game, watch};
use crate::config;
use crate::crash::Generated;
use crate::game::build::BigMapsSites;
use crate::hooks::maps::big_maps;
use crate::log;
use crate::module::Pinned;

/// When `wanted`, lets the editor open worlds up to 256 cells a side, loaded around its camera out to `draw_metres`,
/// and loads a big World Builder world's ground around the player.
pub fn install(pinned: &Pinned, game: &Game, wanted: bool, draw_metres: u32) {
    if !wanted {
        log::line(&format!(
            "big maps: off (big_maps=0 in {}); the world editor and the worlds' terrain are the game's",
            config::FILE_NAME
        ));
        return;
    }
    big_maps::set_draw_distance(draw_metres);
    log::line(&match install_hook(pinned, game) {
        Ok(true) => format!(
            "{ON_LINE}, as far as {} m (objects {} m at most)",
            big_maps::draw_distance(),
            big_maps::OBJECTS_MOST_METRES
        ),
        Ok(false) => ON_LINE.to_owned(),
        Err(why) => format!("big maps: none, {why}; the world editor is the game's"),
    });
    log::line(&match install_streamed(pinned, game) {
        Ok(()) => STREAMED_LINE.to_owned(),
        Err(why) => {
            format!("big maps: no streamed ground, {why}; every world's terrain is the game's")
        }
    });
}

const STREAMED_LINE: &str = "big maps: on, a World Builder world of more than 1024 cells (32 x 32) loads its ground round the player";

// Ground around the player in a big World Builder world. Separate from the editor's hooks: its sites and its code are
// all in the world settings' builder.
fn install_streamed(pinned: &Pinned, game: &Game) -> Result<(), String> {
    game.early_for("the world settings' builder")?;
    let streamed = game
        .places
        .streamed_terrain
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery found the sites in the loaded exe; the load is early, so the game's threads do not run yet.
    let code = unsafe { big_maps::install_streamed(pinned, &game.image, streamed) }
        .map_err(|error| error.to_string())?;
    watch(Generated::StreamedTerrainStub, code);
    Ok(())
}

const ON_LINE: &str = "big maps: on, the world editor opens worlds up to 256 x 256 cells; past 64 a side their \
                       ground and objects load round the camera";

// Ok(true) when the editor's own draw distance went in as well.
fn install_hook(pinned: &Pinned, game: &Game) -> Result<bool, String> {
    game.early_for("the editor's and WorldData's code")?;
    let sites = game
        .places
        .big_maps
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery found the sites in the loaded exe; the load is early, so the game's threads do not run yet.
    let size_checks = unsafe { big_maps::install(pinned, &game.image, sites) }
        .map_err(|error| error.to_string())?;
    watch(Generated::SizeCheckStub, size_checks);
    install_sizes(game, sites);
    Ok(install_reach(game, sites))
}

// The editor's own draw distance; logs why when it does not go in.
fn install_reach(game: &Game, sites: &BigMapsSites) -> bool {
    let why = match &sites.reach {
        // SAFETY: discovery found the sites in the loaded exe; the load is early (`install_hook`).
        Ok(reach) => match unsafe { big_maps::install_reach(&game.image, reach) } {
            Ok(stubs) => {
                watch(Generated::GroundListStub, stubs);
                return true;
            }
            Err(error) => {
                if let Some(stubs) = error.code_left() {
                    watch(Generated::GroundListStub, stubs);
                }
                error.to_string()
            }
        },
        Err(missing) => super::missing_reason(missing),
    };
    log::line(&format!(
        "big maps: no draw distance of the editor's own, {why}; a big world loads as far as the graphics level reaches"
    ));
    false
}

// Lets the New World window take any square side, logging the result either way.
fn install_sizes(game: &Game, sites: &BigMapsSites) {
    let why = match &sites.new_world {
        // SAFETY: discovery found the sites in the loaded exe; the load is early (`install_hook`).
        Ok(new_world) => match unsafe { big_maps::install_new_world(&game.image, new_world) } {
            Ok(()) => {
                log::line(
                    "big maps: the New World window takes a square side of 1 to 256 cells, its two fields mirrored",
                );
                return;
            }
            Err(error) => error.to_string(),
        },
        Err(missing) => super::missing_reason(missing),
    };
    log::line(&format!(
        "big maps: the New World window keeps the game's sizes only, {why}"
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_test_binary_has_no_world_editor_or_builder_so_it_says_none_and_why() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        let ((), lines) =
            log::capture::lines(|| install(&pinned, &super::super::test_game(), true, 4000));
        assert!(
            matches!(&lines[..], [editor, streamed] if editor.starts_with("big maps: none, ")
                && editor.ends_with("; the world editor is the game's")
                && streamed.starts_with("big maps: no streamed ground, ")
                && streamed.ends_with("; every world's terrain is the game's")),
            "{lines:?}"
        );
    }

    #[test]
    fn switched_off_it_touches_nothing_and_names_the_key() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        let ((), lines) =
            log::capture::lines(|| install(&pinned, &super::super::test_game(), false, 4000));
        assert_eq!(
            lines,
            [
                "big maps: off (big_maps=0 in retrofit.ini); the world editor and the worlds' terrain are the game's"
            ]
        );
    }
}
