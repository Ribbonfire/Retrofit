//! The physics levers beside the solver: manifolds, tree pairs, trigger contacts, trigger pairs, the body index, and
//! the J-form path's body-space solve and split. Each logs whether it went in; a lever whose places were not found
//! stays off and the rest still run.

use super::Game;
use crate::config::{self, LeverMode};
use crate::game::bullet::islands::ADD_MANIFOLDS_SLOT;
use crate::game::rtti;
use crate::hooks::optimization::solve_mlcp::BODY_MIN_ROWS;
use crate::hooks::optimization::{
    body_index, island_manifolds, tree_pairs, trigger_contacts, trigger_pairs,
};
use crate::log;
use crate::module::Pinned;

// Logs a lever's outcome and returns its mode for the stats line if it went in.
fn report(
    lever: &str,
    installed: Result<LeverMode, String>,
    on_line: fn(LeverMode) -> String,
) -> Option<LeverMode> {
    log::line(&match &installed {
        Ok(mode) => on_line(*mode),
        Err(why) => format!("{lever}: off, {why}"),
    });
    installed.ok()
}

/// Installs the manifold replacement in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn manifolds(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "manifolds",
        install_manifolds(pinned, game, requested),
        manifolds_on_line,
    )
}

fn install_manifolds(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("manifolds=off in {}", config::FILE_NAME));
    }
    let sites = game
        .places
        .manifolds
        .as_ref()
        .map_err(super::missing_reason)?;
    let slot = rtti::slot_rva(sites.island_manager_vtable_rva, ADD_MANIFOLDS_SLOT)
        .ok_or("the island manager's vtable is at the end of the address space")?;
    // SAFETY: discovery found the manifold places and the island manager's vtable in the loaded exe, with this slot
    // holding addManifoldsToIslands. Only the slot is written, in one atomic step that first checks it still holds the
    // game's function, so a game thread already calling through it gets one function or the other, whole.
    unsafe { island_manifolds::install(pinned, &game.image, sites, slot, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

/// Installs the tree-pair replacement in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn tree_pairs(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "tree pairs",
        install_tree_pairs(pinned, game, requested),
        tree_pairs_on_line,
    )
}

fn install_tree_pairs(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("tree_pairs=off in {}", config::FILE_NAME));
    }
    game.early_for("the game's calls")?;
    let sites = game
        .places
        .tree_pairs
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery found the tree-pair places in the loaded exe and the load is early, so no game thread runs
    // either call yet.
    unsafe { tree_pairs::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn tree_pairs_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "tree pairs: check; the game's traversal finds the touching children of two compounds, \
                             and ours finds them beside it and is compared"
            .to_owned(),
        _ => "tree pairs: on; two compounds' touching children are found with each pair tested when pushed, the leaf \
              calls the game's own in its order"
            .to_owned(),
    }
}

/// Installs the trigger-contact lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn trigger_contacts(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "trigger contacts",
        install_trigger_contacts(pinned, game, requested),
        trigger_contacts_on_line,
    )
}

fn install_trigger_contacts(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("trigger_contacts=off in {}", config::FILE_NAME));
    }
    game.early_for("the game's call of its physics init")?;
    let sites = game
        .places
        .trigger_contacts
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery found the trigger-contact places in the loaded exe and the load is early, so no game thread
    // runs the physics init's call yet.
    unsafe { trigger_contacts::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn trigger_contacts_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "trigger contacts: check; the game's material lookup runs on every contact point it is \
                             called for, and one of a body and a water or area trigger is compared before and after it"
            .to_owned(),
        _ => "trigger contacts: on; the contact points of a body and a water or area trigger skip the game's material \
              lookup, whose friction and restitution only the solver reads, and their pairs never reach it"
            .to_owned(),
    }
}

/// Installs the trigger-pair lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn trigger_pairs(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "trigger pairs",
        install_trigger_pairs(pinned, game, requested),
        trigger_pairs_on_line,
    )
}

fn install_trigger_pairs(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("trigger_pairs=off in {}", config::FILE_NAME));
    }
    let sites = game
        .places
        .trigger_pairs
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery found processCollision, the one vtable slot holding it, the water trigger's vtable, and the
    // contact-processed callback that reads the same user pointer the lever reads. Only that slot is written, in one
    // atomic step that first checks it still holds the game's function, so a game thread already calling through it
    // gets one function or the other, whole.
    unsafe { trigger_pairs::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

/// Installs the body index in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn body_index(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "body index",
        install_body_index(pinned, game, requested),
        body_index_on_line,
    )
}

fn install_body_index(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("body_index=off in {}", config::FILE_NAME));
    }
    game.early_for("the lookup's code")?;
    let sites = game
        .places
        .body_index
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery matched the lookup's whole body against the reference build and read its first 16 bytes. The
    // lookup runs only inside a world, and on an early load none is running, so no thread executes it while its entry
    // is rewritten.
    unsafe { body_index::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn body_index_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "body index: check; the game's scan answers every body lookup by id, and where the map of \
                             ids would have answered with another entry is counted"
            .to_owned(),
        _ => "body index: on; the game's body lookup by id is answered from a map of ids on each thread instead of a \
              scan of every body"
            .to_owned(),
    }
}

fn trigger_pairs_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "trigger pairs: check; the game's narrowphase runs on every part of a creation against the \
                             water, and where the part's point would be kept, whether the game left one is counted"
            .to_owned(),
        _ => "trigger pairs: on; a creation's part against the water keeps the point its manifold holds after the \
              tick's refresh instead of being tested again, and is tested once the point is gone"
            .to_owned(),
    }
}

fn manifolds_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "manifolds: check; the game files the islands' manifolds, and ours files them beside it \
                             and is compared"
            .to_owned(),
        _ => "manifolds: on; the islands' manifolds are filed in two phases, every append and wake the game's own"
            .to_owned(),
    }
}

/// Logs the body-space solve's state and returns its mode for the stats line. Like the split, it runs only on full
/// mode's J-form path; `j_path` says whether that path went in.
pub fn body(requested: LeverMode, j_path: bool) -> Option<LeverMode> {
    log::line(&body_line(requested, j_path));
    (j_path && requested != LeverMode::Off).then_some(requested)
}

fn body_line(requested: LeverMode, j_path: bool) -> String {
    match (requested, j_path) {
        (LeverMode::Off, _) => format!("body: off (body=off in {})", config::FILE_NAME),
        (_, false) => format!(
            "body: off, it needs mode=full's J-form path (body={} asked)",
            requested.name()
        ),
        (LeverMode::On, true) => format!(
            "body: on; a J-form call of {BODY_MIN_ROWS} rows or more is solved in body space, and the dense path \
             takes the rest"
        ),
        (LeverMode::Check, true) => format!(
            "body: check; J-form calls are answered by the dense path, and those of {BODY_MIN_ROWS} rows or more are \
             solved in body space beside it and compared"
        ),
    }
}

/// Logs the split's state and returns its mode for the stats line. The split runs only on full mode's J-form path;
/// `j_path` says whether that path went in.
pub fn split(requested: LeverMode, j_path: bool) -> Option<LeverMode> {
    log::line(&split_line(requested, j_path));
    (j_path && requested != LeverMode::Off).then_some(requested)
}

fn split_line(requested: LeverMode, j_path: bool) -> String {
    match (requested, j_path) {
        (LeverMode::Off, _) => format!("split: off (split=off in {})", config::FILE_NAME),
        (_, false) => format!(
            "split: off, it needs mode=full's J-form path (split={} asked)",
            requested.name()
        ),
        (LeverMode::On, true) => {
            "split: on; a J-form call whose blocks fall into independent parts is answered part by part".to_owned()
        }
        (LeverMode::Check, true) => {
            "split: check; J-form calls are answered whole, and those that fall into independent parts are solved \
             part by part beside it and compared"
                .to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::startup::test_game;

    #[test]
    fn the_body_path_runs_only_as_asked_and_on_the_j_form_path() {
        assert_eq!(body(LeverMode::On, true), Some(LeverMode::On));
        assert_eq!(body(LeverMode::Check, true), Some(LeverMode::Check));
        assert_eq!(body(LeverMode::Off, true), None);
        assert_eq!(body(LeverMode::On, false), None);
        assert_eq!(body(LeverMode::Check, false), None);
    }

    #[test]
    fn the_body_path_s_line_says_why_it_is_off_and_names_its_size_threshold() {
        assert_eq!(
            body_line(LeverMode::Off, true),
            "body: off (body=off in retrofit.ini)"
        );
        assert_eq!(
            body_line(LeverMode::Check, false),
            "body: off, it needs mode=full's J-form path (body=check asked)"
        );
        assert_eq!(
            body_line(LeverMode::On, true),
            "body: on; a J-form call of 144 rows or more is solved in body space, and the dense path takes the rest"
        );
        assert!(body_line(LeverMode::Check, true).starts_with(
            "body: check; J-form calls are answered by the dense path, and those of 144 rows"
        ));
    }

    #[test]
    fn the_split_runs_only_as_asked_and_on_the_j_form_path() {
        assert_eq!(split(LeverMode::On, true), Some(LeverMode::On));
        assert_eq!(split(LeverMode::Check, true), Some(LeverMode::Check));
        assert_eq!(split(LeverMode::Off, true), None);
        assert_eq!(split(LeverMode::On, false), None);
        assert_eq!(split(LeverMode::Check, false), None);
    }

    #[test]
    fn the_split_s_line_says_why_it_is_off() {
        assert_eq!(
            split_line(LeverMode::Off, true),
            "split: off (split=off in retrofit.ini)"
        );
        assert_eq!(
            split_line(LeverMode::Check, false),
            "split: off, it needs mode=full's J-form path (split=check asked)"
        );
        assert!(split_line(LeverMode::On, true).starts_with("split: on; "));
        assert!(split_line(LeverMode::Check, true).starts_with("split: check; "));
    }

    #[test]
    fn manifolds_asked_off_install_nothing_and_say_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_manifolds(&pinned, &test_game(), LeverMode::Off),
            Err("manifolds=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn a_lever_discovery_left_out_installs_nothing_and_says_what_it_lacks() {
        // The test binary is not the game, so discovery finds none of the levers' functions in it.
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        let game = test_game();
        let missing = game.places.manifolds.as_ref().expect_err("no game here");
        assert_eq!(
            install_manifolds(&pinned, &game, LeverMode::On),
            Err(missing.to_string())
        );
    }

    #[test]
    fn the_manifolds_line_says_what_each_mode_does() {
        assert!(manifolds_on_line(LeverMode::On).starts_with("manifolds: on; "));
        assert!(manifolds_on_line(LeverMode::Check).starts_with("manifolds: check; "));
    }

    #[test]
    fn tree_pairs_asked_off_install_nothing_and_say_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_tree_pairs(&pinned, &test_game(), LeverMode::Off),
            Err("tree_pairs=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_tree_pairs_line_says_what_each_mode_does() {
        assert!(tree_pairs_on_line(LeverMode::On).starts_with("tree pairs: on; "));
        assert!(tree_pairs_on_line(LeverMode::Check).starts_with("tree pairs: check; "));
    }

    #[test]
    fn trigger_contacts_asked_off_install_nothing_and_say_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_trigger_contacts(&pinned, &test_game(), LeverMode::Off),
            Err("trigger_contacts=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_trigger_contacts_line_says_what_each_mode_does() {
        assert!(trigger_contacts_on_line(LeverMode::On).starts_with("trigger contacts: on; "));
        assert!(
            trigger_contacts_on_line(LeverMode::Check).starts_with("trigger contacts: check; ")
        );
    }

    #[test]
    fn trigger_pairs_asked_off_install_nothing_and_say_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_trigger_pairs(&pinned, &test_game(), LeverMode::Off),
            Err("trigger_pairs=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_trigger_pairs_line_says_what_each_mode_does() {
        assert!(trigger_pairs_on_line(LeverMode::On).starts_with("trigger pairs: on; "));
        assert!(trigger_pairs_on_line(LeverMode::Check).starts_with("trigger pairs: check; "));
    }

    #[test]
    fn body_index_asked_off_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_body_index(&pinned, &test_game(), LeverMode::Off),
            Err("body_index=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_body_index_line_says_what_each_mode_does() {
        assert!(body_index_on_line(LeverMode::On).starts_with("body index: on; "));
        assert!(body_index_on_line(LeverMode::Check).starts_with("body index: check; "));
    }
}
