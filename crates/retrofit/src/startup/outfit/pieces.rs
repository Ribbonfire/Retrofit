//! Community skins in the character menu. The skins themselves are read later, as the game loads its items (`skins`):
//! only those past quarantine (`quarantine`) go in, and only while the crash guard watches their loads. The hooks go
//! in even for a player with no skins installed, because other players' skins are drawn through them. None of this is
//! a speed-up, so `-noretrofitspeedup` leaves it in.
//!
//! "The wire" below is how a character travels: the character file and the network messages.

use std::path::Path;

use retrofit_update::{layout, workshop};

use super::{Game, quarantine, skins};
use crate::hooks::outfit::pieces::{self, Content, Others, Source};
use crate::log;
use crate::module::Pinned;

/// Puts the skins into the character menu. `modules_dir` is `DLLModules`; with `seen_skins`, skins other players wear
/// are fetched while a world runs. Returns true when characters are read through the wire hook, which the skins switch
/// depends on.
pub fn install(pinned: &Pinned, game: &Game, modules_dir: &Path, seen_skins: bool) -> bool {
    let folder = layout::folder(modules_dir);
    let content = match put_in(pinned, game, modules_dir) {
        Ok(content) => content,
        Err(why) => {
            log::line(&format!("outfit pieces: none, {why}"));
            return false;
        }
    };
    log::line(
        "outfit pieces: on, the community skins go into the character menu with the game's items",
    );
    let icons = icons(pinned, game);
    log::line(&match &icons {
        Ok(()) => "outfit icons: on, the pieces' tiles show their own icons".to_owned(),
        Err(why) => format!("outfit icons: none, {why}"),
    });
    log::line(&names(pinned, game));
    let wire = wire(pinned, game, modules_dir);
    log::line(&match &wire {
        Ok(()) => "outfit wire: on, the character file and the network carry the pieces as vanilla ones with a tag"
            .to_owned(),
        Err(why) => format!("outfit wire: none, {why}"),
    });
    let redress = match &wire {
        Ok(()) => redress(pinned, game),
        Err(_) => Err("no character is read through the wire to read again".to_owned()),
    };
    log::line(&match &redress {
        Ok(()) => "outfit redress: on, the community skins' switch dresses the players of a world again at once"
            .to_owned(),
        Err(why) => format!("outfit redress: none, {why}"),
    });
    let smrtx = smrtx(pinned, modules_dir, content);
    log::line(&match &smrtx {
        Ok(line) => format!("outfit under SM RTX: {line}"),
        Err(why) => format!("outfit under SM RTX: none, {why}"),
    });
    log::line(&seen(
        seen_skins,
        redress.is_ok(),
        smrtx.is_ok(),
        modules_dir,
    ));
    log::line(&match icons {
        Ok(()) => layers(pinned, game, pieces::write_frames(&folder)),
        Err(_) => "outfit layers: none, the tiles' draw is the game's alone".to_owned(),
    });
    wire.is_ok()
}

// The crash guard first, then the pieces' hooks: without the guard, a skin that crashes the game would crash every
// start, so no skin goes in.
fn put_in(pinned: &Pinned, game: &Game, modules_dir: &Path) -> Result<Content, String> {
    game.early_for("the game's item loader and its character code")?;
    let folder = layout::folder(modules_dir);
    let places = &game.places;
    let sites = places.pieces.as_ref().map_err(super::missing_reason)?;
    let parts = (places.piece_parts.as_ref())
        .map_err(|missing| format!("the crash guard: {}", super::missing_reason(missing)))?;
    let content = pieces::own_content(&folder)?;
    // SAFETY: discovery found the sites in the loaded exe, and the load is early, so no game thread runs yet.
    unsafe { pieces::install_guard(pinned, &game.image, parts, &folder) }
        .map_err(|error| format!("the crash guard: {error}"))?;
    let modules = modules_dir.to_owned();
    let source = Source {
        content: content.clone(),
        skins: Box::new(move || quarantine::sort(&layout::folder(&modules), skins::find(&modules))),
        folder,
    };
    // SAFETY: as above.
    unsafe { pieces::install(pinned, &game.image, sites, source) }
        .map_err(|error| error.to_string())?;
    Ok(content)
}

// The pieces' own icons in their tiles. Optional: without it the pieces still go in.
fn icons(pinned: &Pinned, game: &Game) -> Result<(), String> {
    game.places
        .piece_icons
        .as_ref()
        .map_err(super::missing_reason)
        .and_then(|sites| {
            // SAFETY: discovery found the sites in the loaded exe; nothing runs the game's threads yet.
            unsafe { pieces::install_icons(pinned, &game.image, sites) }
                .map_err(|error| error.to_string())
        })
}

// Two layers per slot: a piece drawn over the slot's vanilla pick, its tile framed in blue, once the blue atlases are
// written. Optional and drawn through the icons' tile hook; without it a piece replaces the vanilla pick.
fn layers(pinned: &Pinned, game: &Game, frames: Result<(), String>) -> String {
    let installed = frames.and_then(|()| {
        let sites = game
            .places
            .piece_layers
            .as_ref()
            .map_err(super::missing_reason)?;
        let icons = game
            .places
            .piece_icons
            .as_ref()
            .map_err(super::missing_reason)?;
        // SAFETY: discovery found the sites in the loaded exe; nothing runs the game's threads yet.
        unsafe { pieces::install_layers(pinned, &game.image, sites, icons) }
            .map_err(|error| error.to_string())
    });
    match installed {
        Ok(()) => {
            "outfit layers: on, a piece goes over the slot's vanilla pick, its tile framed in blue"
                .to_owned()
        }
        Err(why) => format!("outfit layers: none, {why}"),
    }
}

// The pieces' titles in the character menu's grid. Optional; without it a piece's label is empty.
fn names(pinned: &Pinned, game: &Game) -> String {
    let installed = game
        .places
        .piece_names
        .as_ref()
        .map_err(super::missing_reason)
        .and_then(|sites| {
            // SAFETY: discovery found the sites in the loaded exe; nothing runs the game's threads yet.
            unsafe { pieces::install_names(pinned, &game.image, sites) }
                .map_err(|error| error.to_string())
        });
    match installed {
        Ok(()) => "outfit names: on, the pieces get their titles in the character menu".to_owned(),
        Err(why) => format!("outfit names: none, {why}"),
    }
}

// Writes the pieces to the character file and the network as vanilla pieces with a tag. Optional; without it they
// carry Retrofit's uuids, which a game without Retrofit resets.
fn wire(pinned: &Pinned, game: &Game, modules_dir: &Path) -> Result<(), String> {
    game.places
        .piece_wire
        .as_ref()
        .map_err(super::missing_reason)
        .and_then(|sites| {
            // SAFETY: discovery found the sites in the loaded exe; nothing runs the game's threads yet.
            unsafe {
                pieces::install_wire(pinned, &game.image, sites, &layout::folder(modules_dir))
            }
            .map_err(|error| error.to_string())
        })
}

// Redresses a world's players as soon as the community skins switch changes. Optional; without it a dressed player
// changes only when their character is next read (on re-entering the world, or their next change). Needs the wire
// hook: it re-reads a player's customization the way the wire reads one, and without the wire no character was read
// that way.
fn redress(pinned: &Pinned, game: &Game) -> Result<(), String> {
    game.places
        .piece_redress
        .as_ref()
        .map_err(super::missing_reason)
        .and_then(|sites| {
            // SAFETY: discovery found the sites in the loaded exe; nothing runs the game's threads yet.
            unsafe { pieces::install_redress(pinned, &game.image, sites) }
                .map_err(|error| error.to_string())
        })
}

// Fetches skins other players wear and puts them on in the tick the redress runs in. If SM RTX cannot be told about
// their folders, the wearer would lose those parts, so under it they stay in vanilla ones.
fn seen(wanted: bool, redress: bool, smrtx: bool, modules_dir: &Path) -> String {
    if !wanted {
        return "seen skins: off (seen_skins=0), no skin is downloaded for another player's look"
            .to_owned();
    }
    if !smrtx {
        return "seen skins: none, SM RTX would not find their files".to_owned();
    }
    let release = modules_dir
        .parent()
        .filter(|release| workshop::in_library(release));
    let (true, Some(release)) = (redress, release) else {
        return "seen skins: none, they need the re-dress and a game in a Steam library".to_owned();
    };
    let (folder, release) = (layout::folder(modules_dir), release.to_owned());
    let list = folder.clone();
    pieces::look_for(Others {
        folder,
        item_folder: Box::new(move |item| workshop::item_folder(&release, item)),
        allowed: Box::new(move |item, folder| quarantine::allows(&list, item, folder)),
    });
    "seen skins: on, Steam downloads a skin another player in a world wears".to_owned()
}

// SM RTX, which replaces the game's dxgi.dll, reloads the pieces by path, and only from folders it treats as active
// mods: Retrofit's own (with the rends) and each skin's. Optional; without it the pieces are missing under SM RTX only.
fn smrtx(pinned: &Pinned, modules_dir: &Path, own: Content) -> Result<String, String> {
    let contents = || {
        let skins = (skins::on_disk(modules_dir).into_iter())
            .filter_map(|(item, folder)| pieces::skin_content(item, &folder).ok());
        [own].into_iter().chain(skins).collect()
    };
    let installed = std::env::current_exe()
        .map_err(|error| format!("the exe's path: {error}"))
        .and_then(|exe| {
            // SAFETY: called at process attach, before SM RTX's first Present makes the hooked calls.
            unsafe { pieces::install_smrtx(pinned, &exe, contents) }
                .map_err(|error| error.to_string())
        });
    installed.map(|outcome| match outcome {
        pieces::SmrtxOutcome::Absent => "no SM RTX".to_owned(),
        pieces::SmrtxOutcome::In(build) => {
            format!("on, SM RTX {build} takes the skins' folders as active mods'")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::build::{PieceSites, Site};
    use crate::game::discover;

    #[test]
    fn the_test_binary_has_no_item_loader_so_it_says_none_and_why() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        let game = super::super::test_game();
        let (switched, lines) =
            log::capture::lines(|| install(&pinned, &game, Path::new("D:/no-such-folder"), true));
        assert!(!switched);
        assert!(
            matches!(&lines[..], [line] if line.starts_with("outfit pieces: none, ") && !line.contains("crash guard")),
            "{lines:?}"
        );
    }

    #[test]
    fn other_players_skins_need_their_key_the_redress_and_a_steam_library() {
        let modules = Path::new(r"D:\Copies\Scrap Mechanic\Release\DLLModules");
        assert!(seen(false, true, true, modules).starts_with("seen skins: off (seen_skins=0)"));
        assert!(seen(true, true, true, modules).starts_with("seen skins: none"));
        let modules = Path::new(r"D:\Steam\steamapps\common\Scrap Mechanic\Release\DLLModules");
        assert!(seen(true, false, true, modules).starts_with("seen skins: none"));
        assert_eq!(
            seen(true, true, false, modules),
            "seen skins: none, SM RTX would not find their files"
        );
        assert!(seen(true, true, true, modules).starts_with("seen skins: on"));
    }

    #[test]
    fn without_the_crash_guard_nothing_goes_in() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        let test_game = super::super::test_game();
        let mut places = discover::discover(&test_game.image);
        // Sites the install never reaches.
        let site = || Site {
            rva: 0,
            bytes: Vec::new(),
        };
        places.pieces = Ok(PieceSites {
            loader_call: site(),
            loader: site(),
            insert: site(),
            grow: site(),
            integrity_call: site(),
            integrity: site(),
            register_call: site(),
            register: site(),
        });
        let game = Game {
            places: Box::leak(Box::new(places)),
            ..test_game
        };
        let (switched, lines) =
            log::capture::lines(|| install(&pinned, &game, Path::new("D:/no-such-folder"), true));
        assert!(!switched);
        assert!(
            matches!(&lines[..], [line] if line.starts_with("outfit pieces: none, the crash guard: ")),
            "{lines:?}"
        );
    }

    #[test]
    fn the_layers_need_the_blue_atlases_written_then_the_pick() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        let game = super::super::test_game();
        assert_eq!(
            layers(&pinned, &game, Err("D:/x could not be written".to_owned())),
            "outfit layers: none, D:/x could not be written"
        );
        let with = layers(&pinned, &game, Ok(()));
        // The test binary has no pick.
        assert!(
            with.starts_with("outfit layers: none, ") && !with.contains("could not be written"),
            "{with}"
        );
    }
}
