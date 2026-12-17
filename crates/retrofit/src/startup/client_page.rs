//! The Gameplay page in a joining client's options. Physics Quality, Keep Advanced and Multiplayer belong to the host,
//! so they are shown but closed; the speed-up row stays live.
//!
//! Physics Quality shows the level the readout reads each step, so the page needs the readout with its level walk.
//! Keep Advanced shows the host's setting (`physics_level::from_host`), with neither button set until the host has
//! sent it.

use std::path::Path;

use super::Game;
use crate::game::build::{IconFolderSites, PieceLayerSites};
use crate::hooks::option_rows::{Row, closed, gameplay, host_set, on_off};
use crate::hooks::physics_level::{from_host, host_row::HostLevelRow};
use crate::hooks::readout;
use crate::log;
use crate::module::Pinned;
use retrofit_update::layout;

/// Opens the Gameplay page in a joining client's options when `readout_in`, and logs whether it did. When `outfit_on`,
/// the host's Keep Advanced reaches the joined players with or without the page: the Outfit part's PlayerManager tick
/// carries the messages (`physics_level::from_host`).
pub fn install(
    pinned: &Pinned,
    game: &Game,
    readout_in: bool,
    outfit_on: bool,
    ini: &Path,
    modules_dir: &Path,
) {
    let server = server(game);
    match &server {
        Ok(server) if outfit_on => from_host::open(*server),
        Ok(_) => log::line(
            "keep advanced: not passed between the host and the players, the Outfit part is off",
        ),
        Err(why) => log::line(&format!(
            "keep advanced: not passed between the host and the players, {why}"
        )),
    }
    let opened = server.and_then(|server| open(pinned, game, readout_in, server, ini, modules_dir));
    log::line(&match opened {
        Ok(()) => "client page: a joining client's options get the Gameplay page, Physics Quality, Keep Advanced \
                   and Multiplayer shown and closed"
            .to_owned(),
        Err(why) => format!("client page: a joining client's options keep no Gameplay page, {why}"),
    });
}

/// The address of the game's server-object pointer, which is set only on the host.
fn server(game: &Game) -> Result<usize, String> {
    let client = (game.places.client_page.as_ref()).map_err(super::missing_reason)?;
    (client.server_rva())
        .and_then(|rva| game.image.place(rva))
        .ok_or_else(|| {
            "the pause menu's and the page's checks are not one compare of the game's server pointer (a Retrofit bug)"
                .to_owned()
        })
}

fn open(
    pinned: &Pinned,
    game: &Game,
    readout_in: bool,
    server: usize,
    ini: &Path,
    modules_dir: &Path,
) -> Result<(), String> {
    if !readout_in {
        return Err("the performance readout, which reads the physics level, is not in".to_owned());
    }
    game.early_for("the pause menu's code")?;
    let places = &game.places;
    let page = (places.page_rows.as_ref()).map_err(super::missing_reason)?;
    let client = (places.client_page.as_ref()).map_err(super::missing_reason)?;
    let row = (places.readout_row.as_ref()).map_err(super::missing_reason)?;
    let readout = (places.readout.as_ref()).map_err(super::missing_reason)?;
    if !readout.reads_level {
        return Err("discovery did not accept the physics level's walk".to_owned());
    }
    // SAFETY: discovery found the sites in the loaded exe before anything was patched, and the load is early, so no
    // menu is built yet.
    unsafe {
        host_set::install(&game.image, row, &readout.mygui).map_err(|error| error.to_string())?;
        closed::install(
            &game.image,
            &readout.mygui,
            client,
            arrow_sites(game),
            &layout::folder(modules_dir),
        )?;
        gameplay::client::add_row(Row::HostPhysics, host_set::add)?;
        host_level_row(game, ini);
        gameplay::client::open(pinned, &game.image, page, client, server)?;
    }
    readout::levels_wanted_by(gameplay::client::joined);
    Ok(())
}

/// The sites that give closed dropdowns their grey arrow: the outfit layers' texture swap and the editor's icon folder
/// registration.
fn arrow_sites(game: &Game) -> Result<(&PieceLayerSites, &IconFolderSites), String> {
    let places = &game.places;
    let layers = (places.piece_layers.as_ref()).map_err(super::missing_reason)?;
    let folders = (places.editor_play.as_ref())
        .and_then(|play| play.icon_folder.as_ref())
        .map_err(super::missing_reason)?;
    Ok((layers, folders))
}

/// Adds the Keep Advanced row to a client's page. If it cannot, the page opens without it and the log says why.
///
/// # Safety
/// The same as for the page's rows in `open`.
unsafe fn host_level_row(game: &Game, ini: &Path) {
    let installed = (game.places.on_off_row.as_ref())
        .map_err(super::missing_reason)
        .and_then(|sites| {
            // SAFETY: the caller's contract.
            unsafe {
                on_off::install::<HostLevelRow>(
                    &game.image,
                    sites,
                    ini.to_path_buf(),
                    gameplay::client::add_row,
                )
            }
            .map_err(|error| error.to_string())
        });
    if let Err(why) = installed {
        log::line(&format!("client page: no Keep Advanced row, {why}"));
    }
}
