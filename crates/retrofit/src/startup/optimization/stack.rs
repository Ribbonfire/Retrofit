//! The speed-ups beside the solver, each a lever with its own key in `retrofit.ini`. Each logs whether it went in; a
//! lever whose places were not found stays off and the rest still run. The body-space solve and the split are part of
//! the solver, so only their log lines are here.

use retrofit_mlcp::Avx2Fma;

use super::Game;
use crate::config::{self, LeverMode};
use crate::game::bullet::islands::ADD_MANIFOLDS_SLOT;
use crate::game::discover::Missing;
use crate::game::rtti;
use crate::hooks::optimization::solve_mlcp::BODY_MIN_ROWS;
use crate::hooks::optimization::{
    body_index, buoyancy, cell_search, ignored_touch, impulse_queue, island_manifolds, lift_aim,
    lift_place, light_place, part_cull, row_solve, sensor_keep, texture_mark, thruster_ray,
    tree_insert, tree_pairs, trigger_contacts, trigger_once, trigger_pairs, trigger_walk, weld_aim,
};
use crate::log;
use crate::module::Pinned;

/// A speed-up with its own mode and log line.
struct Lever {
    /// The lever's key in `retrofit.ini`. The log writes it with spaces.
    setting: &'static str,
    /// The code the lever patches, which a late load cannot do. `None` for a lever that only swaps vtable slots, each
    /// in one atomic step.
    patches: Option<&'static str>,
    /// What the log says the lever does in on mode and in check mode.
    on: &'static str,
    check: &'static str,
}

impl Lever {
    /// Installs the lever unless its setting is off, and logs the outcome. Returns its mode for the stats line if it
    /// went in.
    fn put_in(
        &self,
        game: &Game,
        requested: LeverMode,
        install: impl FnOnce() -> Result<(), String>,
    ) -> Option<LeverMode> {
        let installed = self.installed(game, requested, install);
        log::line(&self.line(&installed));
        installed.ok()
    }

    fn installed(
        &self,
        game: &Game,
        requested: LeverMode,
        install: impl FnOnce() -> Result<(), String>,
    ) -> Result<LeverMode, String> {
        if requested == LeverMode::Off {
            return Err(format!("{}=off in {}", self.setting, config::FILE_NAME));
        }
        if let Some(patches) = self.patches {
            game.early_for(patches)?;
        }
        install().map(|()| requested)
    }

    fn line(&self, installed: &Result<LeverMode, String>) -> String {
        let name = self.setting.replace('_', " ");
        match installed {
            Ok(LeverMode::Check) => format!("{name}: check; {}", self.check),
            Ok(_) => format!("{name}: on; {}", self.on),
            Err(why) => format!("{name}: off, {why}"),
        }
    }
}

/// The places discovery found for a lever, or the reason they are missing.
fn found<S>(sites: &Result<S, Missing>) -> Result<&S, String> {
    sites.as_ref().map_err(super::missing_reason)
}

const MANIFOLDS: Lever = Lever {
    setting: "manifolds",
    patches: None,
    on: "the islands' manifolds are filed in two phases, every append and wake the game's own",
    check: "the game files the islands' manifolds, and ours files them beside it and is compared",
};

pub fn manifolds(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    MANIFOLDS.put_in(game, requested, || {
        let sites = found(&game.places.manifolds)?;
        let slot = rtti::slot_rva(sites.island_manager_vtable_rva, ADD_MANIFOLDS_SLOT)
            .ok_or("the island manager's vtable is at the end of the address space")?;
        // SAFETY: discovery found the manifold places and the island manager's vtable in the loaded exe, with this slot
        // holding addManifoldsToIslands. Only the slot is written, in one atomic step that first checks it still holds
        // the game's function, so a game thread already calling through it gets one function or the other, whole.
        unsafe { island_manifolds::install(pinned, &game.image, sites, slot, requested) }
            .map_err(|error| error.to_string())
    })
}

const TREE_PAIRS: Lever = Lever {
    setting: "tree_pairs",
    patches: Some("the game's calls"),
    on: "two compounds' touching children are found with each pair tested when pushed, the leaf calls the game's \
         own in its order",
    check: "the game's traversal finds the touching children of two compounds, and ours finds them beside it and is \
         compared",
};

pub fn tree_pairs(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    TREE_PAIRS.put_in(game, requested, || {
        let sites = found(&game.places.tree_pairs)?;
        // SAFETY: discovery found the tree-pair places in the loaded exe and the load is early, so no game thread runs
        // either call yet.
        unsafe { tree_pairs::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const TRIGGER_CONTACTS: Lever = Lever {
    setting: "trigger_contacts",
    patches: Some("the game's call of its physics init"),
    on: "the contact points of a body and a water or area trigger skip the game's material lookup, whose \
         friction and restitution only the solver reads, and their pairs never reach it",
    check: "the game's material lookup runs on every contact point it is called for, and one of a body and a water \
         or area trigger is compared before and after it",
};

pub fn trigger_contacts(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    TRIGGER_CONTACTS.put_in(game, requested, || {
        let sites = found(&game.places.trigger_contacts)?;
        // SAFETY: discovery found the trigger-contact places in the loaded exe and the load is early, so no game thread
        // runs the physics init's call yet.
        unsafe { trigger_contacts::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const TRIGGER_PAIRS: Lever = Lever {
    setting: "trigger_pairs",
    patches: None,
    on: "a creation's part against the water keeps the point its manifold holds after the tick's refresh instead \
         of being tested again, and is tested once the point is gone",
    check: "the game's narrowphase runs on every part of a creation against the water, and where the part's point \
         would be kept, whether the game left one is counted",
};

pub fn trigger_pairs(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    TRIGGER_PAIRS.put_in(game, requested, || {
        let sites = found(&game.places.trigger_pairs)?;
        // SAFETY: discovery found processCollision, the one vtable slot holding it, the water trigger's vtable, and the
        // contact-processed callback that reads the same user pointer the lever reads. Only that slot is written, in
        // one atomic step that first checks it still holds the game's function, so a game thread already calling
        // through it gets one function or the other, whole.
        unsafe { trigger_pairs::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const BODY_INDEX: Lever = Lever {
    setting: "body_index",
    patches: Some("the lookup's code"),
    on: "the game's body lookup by id is answered from a map of ids on each thread instead of a scan of every \
         body",
    check: "the game's scan answers every body lookup by id, and where the map of ids would have answered with \
         another entry is counted",
};

pub fn body_index(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    BODY_INDEX.put_in(game, requested, || {
        let sites = found(&game.places.body_index)?;
        // SAFETY: discovery matched the lookup's whole body against the reference build and read its first 16 bytes.
        // The lookup runs only inside a world, and on an early load none is running, so no thread executes it while its
        // entry is rewritten.
        unsafe { body_index::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const IMPULSE_QUEUE: Lever = Lever {
    setting: "impulse_queue",
    patches: Some("the game's call of the turn"),
    on: "the impulses queued for the next tick are passed on whole instead of copied one by one",
    check: "the game copies the impulses queued for the next tick, and Retrofit's are compared with them",
};

pub fn impulse_queue(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    IMPULSE_QUEUE.put_in(game, requested, || {
        let sites = found(&game.places.impulse_queue)?;
        // SAFETY: discovery matched the turn, its caller and the deque code under it against the reference build. The
        // call runs only while a world updates, and on an early load none does.
        unsafe { impulse_queue::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const TRIGGER_WALK: Lever = Lever {
    setting: "trigger_walk",
    patches: Some("the game's calls"),
    on: "parts of a creation that keep their point with the water are left out of the walk over its parts",
    check: "the game walks every part of a creation against the water, and the parts it reaches are compared with \
         Retrofit's",
};

/// The walk may only skip parts that `trigger_pairs` would answer, so it takes the mode that lever was installed with.
pub fn trigger_walk(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
    trigger_pairs: Option<LeverMode>,
) -> Option<LeverMode> {
    TRIGGER_WALK.put_in(game, requested, || {
        needs_kept_points(trigger_pairs)?;
        let sites = found(&game.places.trigger_walk)?;
        // SAFETY: discovery matched the walk, its leaf function, the algorithm that calls them and the code that links
        // a compound's tree against the reference build. The load is early, so no game thread runs either call yet.
        unsafe { trigger_walk::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

fn needs_kept_points(trigger_pairs: Option<LeverMode>) -> Result<(), String> {
    if trigger_pairs == Some(LeverMode::On) {
        Ok(())
    } else {
        Err("it needs trigger_pairs=on".to_owned())
    }
}

const TRIGGER_ONCE: Lever = Lever {
    setting: "trigger_once",
    patches: None,
    on: "a big creation is tested against the water once a tick, and not at all while one of its parts is well \
         under water",
    check: "the game tests a creation against the water twice a tick as before; reads of the first result are counted, \
         and so are creations that should have touched the water and did not",
};

pub fn trigger_once(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    TRIGGER_ONCE.put_in(game, requested, || {
        let sites = found(&game.places.trigger_once)?;
        // SAFETY: discovery matched the algorithm's two functions and the game's read of a trigger's list against the
        // reference build, and read the slots from the vtable that holds them. Only the slots are written, each in one
        // atomic step that first checks it still holds the game's function, so a game thread already calling through
        // one gets one function or the other, whole.
        unsafe { trigger_once::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const PART_CULL: Lever = Lever {
    setting: "part_cull",
    patches: Some("the game's address loads"),
    on: "a creation's parts are tested against each view four at a time",
    check: "the game tests a creation's parts against each view, and its lists are compared with Retrofit's",
};

pub fn part_cull(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    PART_CULL.put_in(game, requested, || {
        let sites = found(&game.places.part_cull)?;
        // SAFETY: discovery matched the function that makes the tasks, both tasks' functions and the ones they jump to
        // against the reference build. The load is early, so no game thread makes a task yet.
        unsafe { part_cull::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const BUOYANCY: Lever = Lever {
    setting: "buoyancy",
    patches: Some("the game's calls"),
    on: "the water's push on the parts of a creation is computed in one loop with the game's arithmetic",
    check: "the game computes the water's push on every part, and each push is compared with Retrofit's",
};

pub fn buoyancy(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    BUOYANCY.put_in(game, requested, || {
        let sites = found(&game.places.buoyancy)?;
        // SAFETY: discovery matched the loop, its caller and the functions it calls against the reference build. The
        // load is early, so no world is running the loop.
        unsafe { buoyancy::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const TREE_INSERT: Lever = Lever {
    setting: "tree_insert",
    patches: Some("the tree's insert"),
    on: "the search for a new part's place in a creation's tree no longer waits for memory on every level",
    check: "the game searches for each new part's place in the tree, and the result is compared with Retrofit's",
};

pub fn tree_insert(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    TREE_INSERT.put_in(game, requested, || {
        let sites = found(&game.places.tree_insert)?;
        // SAFETY: discovery matched insertleaf and the insert that calls it against the reference build. The load is
        // early, so no world runs and nothing is inserted into a tree.
        unsafe { tree_insert::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const SENSOR_KEEP: Lever = Lever {
    setting: "sensor_keep",
    patches: Some("the sensors' look"),
    on: "a sensor with nothing changed near it repeats its last result",
    check: "the game computes every sensor, and those with nothing changed near them are compared with their last \
         result",
};

pub fn sensor_keep(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    SENSOR_KEEP.put_in(game, requested, || {
        let sites = found(&game.places.sensor_keep)?;
        // SAFETY: discovery matched the sensor's step and the sweep it calls against the reference build. The load is
        // early, so no world runs and no sensor sweeps.
        unsafe { sensor_keep::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const LIFT_AIM: Lever = Lever {
    setting: "lift_aim",
    patches: Some("the scripts' list of parts"),
    on: "the lift's script checks one part of each kind instead of every part",
    check: "the lift's script checks every part, and the result is compared with that of one part of each kind",
};

pub fn lift_aim(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    LIFT_AIM.put_in(game, requested, || {
        let sites = found(&game.places.lift_aim)?;
        // The exe is in a folder of its own next to `Data`.
        let exe = std::env::current_exe().map_err(|error| format!("the exe's path: {error}"))?;
        let folder = exe
            .ancestors()
            .nth(2)
            .ok_or("the exe is in no folder of the game's")?;
        // SAFETY: discovery matched the script function and the ones it calls against the reference build. The load is
        // early, so no script runs.
        unsafe { lift_aim::install(pinned, &game.image, sites, folder, requested) }
            .map_err(|error| error.to_string())
    })
}

const LIFT_PLACE: Lever = Lever {
    setting: "lift_place",
    patches: Some("the lift's place"),
    on: "the part found on the lift last time is tried first",
    check: "the game searches for a part on the lift every time, and its answer is compared with Retrofit's",
};

pub fn lift_place(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    LIFT_PLACE.put_in(game, requested, || {
        let sites = found(&game.places.lift_place)?;
        // SAFETY: discovery matched the functions and the calls between them against the reference build. The load is
        // early, so no world runs.
        unsafe { lift_place::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const IGNORED_TOUCH: Lever = Lever {
    setting: "ignored_touch",
    patches: Some("the game's calls"),
    on: "contacts with objects the game's test ignores are not computed",
    check: "contacts with ignored objects are computed, and answers they change are counted",
};

pub fn ignored_touch(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    IGNORED_TOUCH.put_in(game, requested, || {
        let sites = found(&game.places.ignored_touch)?;
        // SAFETY: discovery matched the functions and the call between them against the reference build. The load is
        // early, so no game thread runs the call yet.
        unsafe { ignored_touch::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const CELL_SEARCH: Lever = Lever {
    setting: "cell_search",
    patches: Some("the game's calls"),
    on: "the search for a part in its ground square's list compares four entries at once",
    check: "the game searches too, and the two answers are compared",
};

pub fn cell_search(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    CELL_SEARCH.put_in(game, requested, || {
        let sites = found(&game.places.cell_search)?;
        // SAFETY: discovery matched the functions and the call between them against the reference build. The load is
        // early, so no game thread runs the call yet.
        unsafe { cell_search::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const THRUSTER_RAY: Lever = Lever {
    setting: "thruster_ray",
    patches: Some("the game's calls"),
    on: "a thruster with no flame and no effect to show casts no ray",
    check: "every ray is cast, and skipped ones whose effect did show are counted",
};

pub fn thruster_ray(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    THRUSTER_RAY.put_in(game, requested, || {
        let sites = found(&game.places.thruster_ray)?;
        // SAFETY: discovery matched the step, the ray it casts and their call against the reference build. The load is
        // early, so no world runs and no thruster steps.
        unsafe { thruster_ray::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const TEXTURE_MARK: Lever = Lever {
    setting: "texture_mark",
    patches: Some("the game's calls"),
    on: "a model's meshes and textures are marked as in use once per view",
    check: "the game marks them for every part, and the marks are compared with what Retrofit expects",
};

pub fn texture_mark(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    TEXTURE_MARK.put_in(game, requested, || {
        let sites = found(&game.places.texture_mark)?;
        // SAFETY: discovery matched the functions and the calls between them against the reference build. The load is
        // early, so nothing is drawn yet.
        unsafe { texture_mark::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const LIGHT_PLACE: Lever = Lever {
    setting: "light_place",
    patches: Some("the game's calls"),
    on: "lamps that have not moved are skipped",
    check: "the game computes every lamp, and the result is compared with the stored one",
};

pub fn light_place(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    LIGHT_PLACE.put_in(game, requested, || {
        let sites = found(&game.places.light_place)?;
        // SAFETY: discovery matched the walk, its two calls and the lamps' step against the reference build. The load
        // is early, so no world runs.
        unsafe { light_place::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const WELD_AIM: Lever = Lever {
    setting: "weld_aim",
    patches: Some("the game's calls"),
    on: "the weld tool checks one part of each kind instead of every part",
    check: "the weld tool checks every part, and the result is compared with that of one part of each kind",
};

pub fn weld_aim(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    WELD_AIM.put_in(game, requested, || {
        let sites = found(&game.places.weld_aim)?;
        // SAFETY: discovery matched the functions and the call between them against the reference build. The load is
        // early, so no game thread runs the call yet.
        unsafe { weld_aim::install(pinned, &game.image, sites, requested) }
            .map_err(|error| error.to_string())
    })
}

const ROW_SOLVE: Lever = Lever {
    setting: "row_solve",
    patches: None,
    on: "where joints and contacts are solved row by row, rows that change nothing are not written back",
    check: "the game solves joints and contacts row by row, and its result is compared with Retrofit's",
};

pub fn row_solve(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    ROW_SOLVE.put_in(game, requested, || {
        let cpu = Avx2Fma::detect().ok_or("this CPU lacks AVX2 or FMA")?;
        let sites = found(&game.places.row_solve)?;
        // SAFETY: discovery matched the solver's setup, its iterations and its row functions against the reference
        // build, and read the slot from the vtable that holds them. Only that slot is written, in one atomic step that
        // first checks it still holds the game's function, so a game thread already calling through it gets one
        // function or the other, whole.
        unsafe { row_solve::install(pinned, &game.image, sites, cpu, requested) }
            .map_err(|error| error.to_string())
    })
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
    use crate::features::Part;
    use crate::late_load::LoadTime;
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

    type PutIn = fn(&Pinned, &Game, LeverMode) -> Option<LeverMode>;

    const LEVERS: [(&Lever, PutIn); 21] = [
        (&MANIFOLDS, manifolds),
        (&TREE_PAIRS, tree_pairs),
        (&TRIGGER_CONTACTS, trigger_contacts),
        (&TRIGGER_PAIRS, trigger_pairs),
        (&BODY_INDEX, body_index),
        (&IMPULSE_QUEUE, impulse_queue),
        (&TRIGGER_WALK, |pinned, game, mode| {
            trigger_walk(pinned, game, mode, Some(LeverMode::On))
        }),
        (&TRIGGER_ONCE, trigger_once),
        (&PART_CULL, part_cull),
        (&BUOYANCY, buoyancy),
        (&TREE_INSERT, tree_insert),
        (&SENSOR_KEEP, sensor_keep),
        (&LIFT_AIM, lift_aim),
        (&LIFT_PLACE, lift_place),
        (&IGNORED_TOUCH, ignored_touch),
        (&CELL_SEARCH, cell_search),
        (&THRUSTER_RAY, thruster_ray),
        (&TEXTURE_MARK, texture_mark),
        (&LIGHT_PLACE, light_place),
        (&WELD_AIM, weld_aim),
        (&ROW_SOLVE, row_solve),
    ];

    #[test]
    fn each_speed_up_with_a_mode_is_one_of_these_levers_or_says_its_line_elsewhere() {
        let mut ours: Vec<&str> = LEVERS.iter().map(|(lever, _)| lever.setting).collect();
        // The solver's two levers, the solver itself, the motor hold, LuaJIT and the physics level.
        ours.extend(["body", "split", "mode", "hold", "lua_jit", "physics_level"]);
        ours.sort_unstable();
        let mut settings = Part::Optimization.settings().to_vec();
        settings.sort_unstable();
        assert_eq!(ours, settings);
    }

    #[test]
    fn a_lever_s_line_says_its_mode_and_what_that_does() {
        assert_eq!(
            TREE_INSERT.line(&Ok(LeverMode::On)),
            "tree insert: on; the search for a new part's place in a creation's tree no longer waits for memory on \
             every level"
        );
        assert_eq!(
            TREE_INSERT.line(&Err("why".to_owned())),
            "tree insert: off, why"
        );
        for (lever, _) in LEVERS {
            let name = lever.setting.replace('_', " ");
            let [on, check] = [LeverMode::On, LeverMode::Check].map(|mode| lever.line(&Ok(mode)));
            assert!(on.starts_with(&format!("{name}: on; ")), "{on}");
            assert!(check.starts_with(&format!("{name}: check; ")), "{check}");
        }
    }

    #[test]
    fn a_lever_asked_off_installs_nothing_and_says_so() {
        let game = test_game();
        for (lever, _) in LEVERS {
            let installed = lever.installed(&game, LeverMode::Off, || unreachable!("it is off"));
            let why = format!("{}=off in retrofit.ini", lever.setting);
            assert_eq!(installed, Err(why));
        }
    }

    #[test]
    fn a_lever_that_went_in_gives_its_mode_and_one_that_did_not_gives_why() {
        let game = test_game();
        for mode in [LeverMode::On, LeverMode::Check] {
            assert_eq!(TREE_PAIRS.installed(&game, mode, || Ok(())), Ok(mode));
            let failed = TREE_PAIRS.installed(&game, mode, || Err("why".to_owned()));
            assert_eq!(failed, Err("why".to_owned()));
        }
    }

    #[test]
    fn a_late_load_leaves_out_every_lever_that_patches_code() {
        let mut game = test_game();
        game.load = LoadTime::Late;
        let mut went_in = Vec::new();
        for (lever, _) in LEVERS {
            match (
                lever.installed(&game, LeverMode::On, || Ok(())),
                lever.patches,
            ) {
                (Ok(_), None) => went_in.push(lever.setting),
                (Err(why), Some(patches)) => assert!(why.contains(patches), "{why}"),
                (installed, _) => panic!("{}: {installed:?}", lever.setting),
            }
        }
        assert_eq!(
            went_in,
            ["manifolds", "trigger_pairs", "trigger_once", "row_solve"]
        );
    }

    #[test]
    fn in_another_program_no_lever_goes_in() {
        // The test binary is not the game, so discovery finds none of the levers' functions in it.
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        let game = test_game();
        for (lever, put_in) in LEVERS {
            assert_eq!(
                put_in(&pinned, &game, LeverMode::On),
                None,
                "{}",
                lever.setting
            );
        }
        let missing = game.places.manifolds.as_ref().expect_err("no game here");
        assert_eq!(found(&game.places.manifolds), Err(missing.to_string()));
    }

    #[test]
    fn the_trigger_walk_goes_in_only_beside_trigger_pairs_that_are_on() {
        assert_eq!(needs_kept_points(Some(LeverMode::On)), Ok(()));
        for pairs in [None, Some(LeverMode::Check)] {
            assert_eq!(
                needs_kept_points(pairs),
                Err("it needs trigger_pairs=on".to_owned())
            );
        }
    }
}
