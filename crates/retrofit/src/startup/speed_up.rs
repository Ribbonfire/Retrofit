//! The Gameplay page row that turns the speed-ups off and on while the game runs (`crate::speed_up`). It is added
//! whenever they are on at startup and switches the ones that went in.

use std::path::Path;

use super::Game;
use crate::hooks::option_rows::{gameplay, on_off};
use crate::hooks::speed_up_row::SpeedUpRow;
use crate::log;
use crate::module::Pinned;
use crate::speed_up;

/// Adds the row below the physics level row on the Gameplay page and loads the list of worlds it was left off in. Logs
/// and returns whether it went in.
pub fn install_row(pinned: &Pinned, game: &Game, ini: &Path) -> bool {
    if let Err(why) = add(pinned, game, ini) {
        log::line(&format!("speed-up: no row on the Gameplay page, {why}"));
        return false;
    }
    if let Some(folder) = ini.parent() {
        speed_up::worlds::open(folder);
    }
    log::line("speed-up: its On/Off row goes on the Gameplay page");
    true
}

/// Logs whether the row's state is kept per world. That needs PlayState's start hooked (`worlds_seen`, from
/// `notices::in_worlds`) and the save path's location pinned by discovery.
pub fn say_kept(game: &Game, worlds_seen: bool) {
    let pinned = (game.places.alert.as_ref()).is_ok_and(|alert| alert.save_path_pinned);
    log::line(if worlds_seen && pinned {
        "speed-up: the row is kept per world"
    } else {
        "speed-up: the row holds in each world until the world is left, not kept per world: no world's save path is \
         read at this start"
    });
}

fn add(pinned: &Pinned, game: &Game, ini: &Path) -> Result<(), String> {
    game.early_for("the Gameplay page's rows")?;
    let page = (game.places.page_rows.as_ref()).map_err(super::missing_reason)?;
    let sites = (game.places.on_off_row.as_ref()).map_err(super::missing_reason)?;
    // SAFETY: discovery found the page's and the row's sites in the loaded exe before anything was patched, and the
    // load is early, so no page is built yet.
    unsafe {
        on_off::install::<SpeedUpRow>(&game.image, sites, ini.to_path_buf(), |row, add| {
            gameplay::add_row(pinned, &game.image, page, row, add)?;
            // A joining client's page gets the row too, once that page is opened to clients (`client_page`).
            gameplay::client::add_row(row, add)
        })
    }
    .map_err(|error| error.to_string())
}
