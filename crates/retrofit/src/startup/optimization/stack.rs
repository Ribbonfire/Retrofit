//! The speed-ups beside the solver, each a lever with its own key in `retrofit.ini`. Each logs whether it went in; a
//! lever whose places were not found stays off and the rest still run. The body-space solve and the split are part of
//! the solver, so only their log lines are here.

use retrofit_mlcp::Avx2Fma;

use super::Game;
use crate::config::{self, LeverMode};
use crate::game::bullet::islands::ADD_MANIFOLDS_SLOT;
use crate::game::rtti;
use crate::hooks::optimization::solve_mlcp::BODY_MIN_ROWS;
use crate::hooks::optimization::{
    body_index, buoyancy, cell_search, ignored_touch, impulse_queue, island_manifolds, lift_aim,
    lift_place, light_place, part_cull, row_solve, sensor_keep, texture_mark, thruster_ray,
    tree_insert, tree_pairs, trigger_contacts, trigger_once, trigger_pairs, trigger_walk, weld_aim,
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

/// Installs the impulse-queue lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn impulse_queue(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "impulse queue",
        install_impulse_queue(pinned, game, requested),
        impulse_queue_on_line,
    )
}

fn install_impulse_queue(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("impulse_queue=off in {}", config::FILE_NAME));
    }
    game.early_for("the game's call of the turn")?;
    let sites = game
        .places
        .impulse_queue
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery matched the turn, its caller and the deque code under it against the reference build. The call
    // runs only while a world updates, and on an early load none does.
    unsafe { impulse_queue::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn impulse_queue_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "impulse queue: check; the game copies the impulses queued for the next tick, and ours are \
                             compared with them"
            .to_owned(),
        _ => "impulse queue: on; the impulses queued for the next tick are handed over whole instead of copied one by \
              one"
            .to_owned(),
    }
}

/// Installs the trigger-walk lever in the `requested` mode. `trigger_pairs` is the mode that lever went in with: the
/// walk may leave out only parts it would answer. Returns the mode for the stats line if it went in.
pub fn trigger_walk(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
    trigger_pairs: Option<LeverMode>,
) -> Option<LeverMode> {
    report(
        "trigger walk",
        install_trigger_walk(pinned, game, requested, trigger_pairs),
        trigger_walk_on_line,
    )
}

fn install_trigger_walk(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
    trigger_pairs: Option<LeverMode>,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("trigger_walk=off in {}", config::FILE_NAME));
    }
    if trigger_pairs != Some(LeverMode::On) {
        return Err("it needs trigger_pairs=on".to_owned());
    }
    game.early_for("the game's calls")?;
    let sites = game
        .places
        .trigger_walk
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery matched the walk, its leaf function, the algorithm that calls them and the code that links a
    // compound's tree against the reference build. The load is early, so no game thread runs either call yet.
    unsafe { trigger_walk::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn trigger_walk_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "trigger walk: check; the game walks every part of a creation against the water, and the \
                             parts it reaches are compared with the ones ours would take"
            .to_owned(),
        _ => "trigger walk: on; a creation's parts that keep their point with the water are left out of the walk over \
              its parts"
            .to_owned(),
    }
}

/// Installs the trigger-once lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn trigger_once(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "trigger once",
        install_trigger_once(pinned, game, requested),
        trigger_once_on_line,
    )
}

fn install_trigger_once(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("trigger_once=off in {}", config::FILE_NAME));
    }
    let sites = game
        .places
        .trigger_once
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery matched the algorithm's two functions and the look at a trigger's list against the reference
    // build, and read the slots from the vtable that holds them.
    unsafe { trigger_once::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn trigger_once_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "trigger once: check; the game works a creation out against the water twice a tick as \
                             before; whoever asks for the points of the physics step's turn is counted, and so is a \
                             creation that was sure to touch and does not"
            .to_owned(),
        _ => "trigger once: on; a big creation is worked out against the water once a tick, for the water's own list, \
              and not at all while one of its parts is surely in the water"
            .to_owned(),
    }
}

/// Installs the part-cull lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn part_cull(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "part cull",
        install_part_cull(pinned, game, requested),
        part_cull_on_line,
    )
}

fn install_part_cull(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("part_cull=off in {}", config::FILE_NAME));
    }
    game.early_for("the game's address loads")?;
    let sites = game
        .places
        .part_cull
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery matched the function that makes the tasks, both tasks' functions and the ones they jump to
    // against the reference build. The load is early, so no game thread makes a task yet.
    unsafe { part_cull::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn part_cull_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => {
            "part cull: check; the game tests a creation's parts against what a view sees, and the \
                             parts it lists are compared with ours"
                .to_owned()
        }
        _ => "part cull: on; a creation's parts are tested against what a view sees four at a time"
            .to_owned(),
    }
}

/// Installs the buoyancy lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn buoyancy(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "buoyancy",
        install_buoyancy(pinned, game, requested),
        buoyancy_on_line,
    )
}

fn install_buoyancy(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("buoyancy=off in {}", config::FILE_NAME));
    }
    game.early_for("the game's calls")?;
    let sites = game
        .places
        .buoyancy
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery matched the loop, its caller and the functions it calls against the reference build. The load is
    // early, so no world runs and nothing goes through the loop.
    unsafe { buoyancy::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn buoyancy_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "buoyancy: check; the game works out the water's push on every part as before, and each \
                             push is compared with ours"
            .to_owned(),
        _ => "buoyancy: on; the water's push on the parts of a creation is worked out in one go, with the game's sums"
            .to_owned(),
    }
}

/// Installs the tree-insert lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn tree_insert(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "tree insert",
        install_tree_insert(pinned, game, requested),
        tree_insert_on_line,
    )
}

fn install_tree_insert(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("tree_insert=off in {}", config::FILE_NAME));
    }
    game.early_for("the tree's insert")?;
    let sites = game
        .places
        .tree_insert
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery matched insertleaf and the insert that calls it against the reference build. The load is early,
    // so no world runs and nothing is put into a tree.
    unsafe { tree_insert::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn tree_insert_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "tree insert: check; the game walks down a tree for each new part as before, and where it \
                             stops is compared with ours"
            .to_owned(),
        _ => "tree insert: on; the walk down a tree for each new part of a creation no longer waits at every level"
            .to_owned(),
    }
}

/// Installs the sensor-keep lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn sensor_keep(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "sensor keep",
        install_sensor_keep(pinned, game, requested),
        sensor_keep_on_line,
    )
}

fn install_sensor_keep(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("sensor_keep=off in {}", config::FILE_NAME));
    }
    game.early_for("the sensors' look")?;
    let sites = game
        .places
        .sensor_keep
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery matched the sensor's look and the sweep it calls against the reference build. The load is early,
    // so no world runs and no sensor looks.
    unsafe { sensor_keep::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn sensor_keep_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "sensor keep: check; the game works out each sensor's look as before, and the ones with \
                             nothing changed near them are compared with the look before"
            .to_owned(),
        _ => "sensor keep: on; a sensor with nothing changed near it is not worked out anew each tick".to_owned(),
    }
}

/// Installs the lift-aim lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn lift_aim(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "lift aim",
        install_lift_aim(pinned, game, requested),
        lift_aim_on_line,
    )
}

fn install_lift_aim(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("lift_aim=off in {}", config::FILE_NAME));
    }
    game.early_for("the scripts' list of parts")?;
    let sites = game
        .places
        .lift_aim
        .as_ref()
        .map_err(super::missing_reason)?;
    // The exe lies in a folder of its own beside `Data`.
    let exe = std::env::current_exe().map_err(|error| format!("the exe's path: {error}"))?;
    let folder = exe
        .ancestors()
        .nth(2)
        .ok_or("the exe is in no folder of the game's")?;
    // SAFETY: discovery matched the script function and the ones it calls against the reference build. The load is early,
    // so no script runs.
    unsafe { lift_aim::install(pinned, &game.image, sites, folder, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn lift_aim_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "lift aim: check; the lift's script goes through every part as before, and the answer of one \
                             part of each kind is compared with that of all"
            .to_owned(),
        _ => "lift aim: on; the lift's script asks one part of each kind whether it can be lifted, not every part"
            .to_owned(),
    }
}

/// Installs the lift-place lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn lift_place(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "lift place",
        install_lift_place(pinned, game, requested),
        lift_place_on_line,
    )
}

fn install_lift_place(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("lift_place=off in {}", config::FILE_NAME));
    }
    game.early_for("the lift's place")?;
    let sites = game
        .places
        .lift_place
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery matched the functions and the calls between them against the reference build. The load is early,
    // so no world runs.
    unsafe { lift_place::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn lift_place_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "lift place: check; the game looks for a part on the lift each time, and its answer is compared with ours"
            .to_owned(),
        _ => "lift place: on; whether the lift still holds a creation is seen from the part that lay on it before"
            .to_owned(),
    }
}

/// Installs the ignored-touch lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn ignored_touch(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "ignored touch",
        install_ignored_touch(pinned, game, requested),
        ignored_touch_on_line,
    )
}

fn install_ignored_touch(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("ignored_touch=off in {}", config::FILE_NAME));
    }
    game.early_for("the game's calls")?;
    let sites = game
        .places
        .ignored_touch
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery matched the functions and the call between them against the reference build. The load is early, so
    // no game thread runs the call yet.
    unsafe { ignored_touch::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn ignored_touch_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "ignored touch: check; the game works out what it leaves out, and whether that changes the answer is counted"
            .to_owned(),
        _ => "ignored touch: on; how something touches a thing the game leaves out is not worked out"
            .to_owned(),
    }
}

/// Installs the cell-search lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn cell_search(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "cell search",
        install_cell_search(pinned, game, requested),
        cell_search_on_line,
    )
}

fn install_cell_search(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("cell_search=off in {}", config::FILE_NAME));
    }
    game.early_for("the game's calls")?;
    let sites = game
        .places
        .cell_search
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery matched the functions and the call between them against the reference build. The load is early, so
    // no game thread runs the call yet.
    unsafe { cell_search::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn cell_search_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => {
            "cell search: check; the game searches too, and the two answers are compared".to_owned()
        }
        _ => "cell search: on; a part is looked for four at a time among those of its square"
            .to_owned(),
    }
}

/// Installs the thruster-ray lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn thruster_ray(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "thruster ray",
        install_thruster_ray(pinned, game, requested),
        thruster_ray_on_line,
    )
}

fn install_thruster_ray(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("thruster_ray=off in {}", config::FILE_NAME));
    }
    game.early_for("the game's calls")?;
    let sites = game
        .places
        .thruster_ray
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery matched the functions and the call between them against the reference build. The load is early, so
    // no game thread runs the call yet.
    unsafe { thruster_ray::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn thruster_ray_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => {
            "thruster ray: check; each ray is sent, and a needless one that shows is counted"
                .to_owned()
        }
        _ => "thruster ray: on; a thruster that shows nothing sends no ray along its flame"
            .to_owned(),
    }
}

/// Installs the texture-mark lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn texture_mark(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "texture mark",
        install_texture_mark(pinned, game, requested),
        texture_mark_on_line,
    )
}

fn install_texture_mark(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("texture_mark=off in {}", config::FILE_NAME));
    }
    game.early_for("the game's calls")?;
    let sites = game
        .places
        .texture_mark
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery matched the functions and the call between them against the reference build. The load is early, so
    // no game thread runs the call yet.
    unsafe { texture_mark::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn texture_mark_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "texture mark: check; the game marks every model, and what the lever takes it to say is compared"
            .to_owned(),
        _ => "texture mark: on; a model is marked as used once for all its parts in sight"
            .to_owned(),
    }
}

/// Installs the light-place lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn light_place(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "light place",
        install_light_place(pinned, game, requested),
        light_place_on_line,
    )
}

fn install_light_place(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("light_place=off in {}", config::FILE_NAME));
    }
    game.early_for("the game's calls")?;
    let sites = game
        .places
        .light_place
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery matched the functions and the call between them against the reference build. The load is early, so
    // no game thread runs the call yet.
    unsafe { light_place::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn light_place_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => {
            "light place: check; the game works out every lamp, and the place kept is compared"
                .to_owned()
        }
        _ => "light place: on; a lamp whose light is where it belongs is left out".to_owned(),
    }
}

/// Installs the weld-aim lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn weld_aim(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "weld aim",
        install_weld_aim(pinned, game, requested),
        weld_aim_on_line,
    )
}

fn install_weld_aim(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("weld_aim=off in {}", config::FILE_NAME));
    }
    game.early_for("the game's calls")?;
    let sites = game
        .places
        .weld_aim
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery matched the functions and the call between them against the reference build. The load is early, so
    // no game thread runs the call yet.
    unsafe { weld_aim::install(pinned, &game.image, sites, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn weld_aim_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "weld aim: check; the weld tool asks every part, and what one of each kind says is compared"
            .to_owned(),
        _ => "weld aim: on; the weld tool asks one part of each kind whether it can be welded"
            .to_owned(),
    }
}

/// Installs the row-solve lever in the `requested` mode. Returns the mode for the stats line if it went in.
pub fn row_solve(pinned: &Pinned, game: &Game, requested: LeverMode) -> Option<LeverMode> {
    report(
        "row solve",
        install_row_solve(pinned, game, requested),
        row_solve_on_line,
    )
}

fn install_row_solve(
    pinned: &Pinned,
    game: &Game,
    requested: LeverMode,
) -> Result<LeverMode, String> {
    if requested == LeverMode::Off {
        return Err(format!("row_solve=off in {}", config::FILE_NAME));
    }
    let cpu = Avx2Fma::detect().ok_or("this CPU lacks AVX2 or FMA")?;
    let sites = game
        .places
        .row_solve
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery matched the solver's setup, its iterations and its row functions against the reference build,
    // and read the slot from the vtable that holds them.
    unsafe { row_solve::install(pinned, &game.image, sites, cpu, requested) }
        .map_err(|error| error.to_string())?;
    Ok(requested)
}

fn row_solve_on_line(mode: LeverMode) -> String {
    match mode {
        LeverMode::Check => "row solve: check; the game solves joints and contacts row by row as before, and what it \
                             ends with is compared with ours"
            .to_owned(),
        _ => "row solve: on; where joints and contacts are solved row by row, a row that changes nothing writes nothing"
            .to_owned(),
    }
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
    fn the_impulse_queue_asked_off_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_impulse_queue(&pinned, &test_game(), LeverMode::Off),
            Err("impulse_queue=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_trigger_walk_asked_off_or_without_trigger_pairs_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        let install =
            |requested, pairs| install_trigger_walk(&pinned, &test_game(), requested, pairs);
        assert_eq!(
            install(LeverMode::Off, Some(LeverMode::On)),
            Err("trigger_walk=off in retrofit.ini".to_owned())
        );
        for pairs in [None, Some(LeverMode::Check)] {
            assert_eq!(
                install(LeverMode::On, pairs),
                Err("it needs trigger_pairs=on".to_owned())
            );
        }
    }

    #[test]
    fn trigger_once_asked_off_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_trigger_once(&pinned, &test_game(), LeverMode::Off),
            Err("trigger_once=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_trigger_once_line_says_what_each_mode_does() {
        assert!(trigger_once_on_line(LeverMode::On).starts_with("trigger once: on; "));
        assert!(trigger_once_on_line(LeverMode::Check).starts_with("trigger once: check; "));
    }

    #[test]
    fn the_part_cull_asked_off_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_part_cull(&pinned, &test_game(), LeverMode::Off),
            Err("part_cull=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_row_solve_asked_off_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_row_solve(&pinned, &test_game(), LeverMode::Off),
            Err("row_solve=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_row_solve_line_says_what_each_mode_does() {
        assert!(row_solve_on_line(LeverMode::On).starts_with("row solve: on; "));
        assert!(row_solve_on_line(LeverMode::Check).starts_with("row solve: check; "));
    }

    #[test]
    fn the_buoyancy_asked_off_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_buoyancy(&pinned, &test_game(), LeverMode::Off),
            Err("buoyancy=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_buoyancy_line_says_what_each_mode_does() {
        assert!(buoyancy_on_line(LeverMode::On).starts_with("buoyancy: on; "));
        assert!(buoyancy_on_line(LeverMode::Check).starts_with("buoyancy: check; "));
    }

    #[test]
    fn the_tree_insert_asked_off_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_tree_insert(&pinned, &test_game(), LeverMode::Off),
            Err("tree_insert=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_tree_insert_line_says_what_each_mode_does() {
        assert!(tree_insert_on_line(LeverMode::On).starts_with("tree insert: on; "));
        assert!(tree_insert_on_line(LeverMode::Check).starts_with("tree insert: check; "));
    }

    #[test]
    fn the_sensor_keep_asked_off_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_sensor_keep(&pinned, &test_game(), LeverMode::Off),
            Err("sensor_keep=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_sensor_keep_line_says_what_each_mode_does() {
        assert!(sensor_keep_on_line(LeverMode::On).starts_with("sensor keep: on; "));
        assert!(sensor_keep_on_line(LeverMode::Check).starts_with("sensor keep: check; "));
    }

    #[test]
    fn the_lift_aim_asked_off_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_lift_aim(&pinned, &test_game(), LeverMode::Off),
            Err("lift_aim=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_lift_aim_line_says_what_each_mode_does() {
        assert!(lift_aim_on_line(LeverMode::On).starts_with("lift aim: on; "));
        assert!(lift_aim_on_line(LeverMode::Check).starts_with("lift aim: check; "));
    }

    #[test]
    fn the_lift_place_asked_off_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_lift_place(&pinned, &test_game(), LeverMode::Off),
            Err("lift_place=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_lift_place_line_says_what_each_mode_does() {
        assert!(lift_place_on_line(LeverMode::On).starts_with("lift place: on; "));
        assert!(lift_place_on_line(LeverMode::Check).starts_with("lift place: check; "));
    }

    #[test]
    fn the_ignored_touch_asked_off_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_ignored_touch(&pinned, &test_game(), LeverMode::Off),
            Err("ignored_touch=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_ignored_touch_line_says_what_each_mode_does() {
        assert!(ignored_touch_on_line(LeverMode::On).starts_with("ignored touch: on; "));
        assert!(ignored_touch_on_line(LeverMode::Check).starts_with("ignored touch: check; "));
    }

    #[test]
    fn the_cell_search_asked_off_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_cell_search(&pinned, &test_game(), LeverMode::Off),
            Err("cell_search=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_cell_search_line_says_what_each_mode_does() {
        assert!(cell_search_on_line(LeverMode::On).starts_with("cell search: on; "));
        assert!(cell_search_on_line(LeverMode::Check).starts_with("cell search: check; "));
    }

    #[test]
    fn the_thruster_ray_asked_off_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_thruster_ray(&pinned, &test_game(), LeverMode::Off),
            Err("thruster_ray=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_thruster_ray_line_says_what_each_mode_does() {
        assert!(thruster_ray_on_line(LeverMode::On).starts_with("thruster ray: on; "));
        assert!(thruster_ray_on_line(LeverMode::Check).starts_with("thruster ray: check; "));
    }

    #[test]
    fn the_texture_mark_asked_off_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_texture_mark(&pinned, &test_game(), LeverMode::Off),
            Err("texture_mark=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_texture_mark_line_says_what_each_mode_does() {
        assert!(texture_mark_on_line(LeverMode::On).starts_with("texture mark: on; "));
        assert!(texture_mark_on_line(LeverMode::Check).starts_with("texture mark: check; "));
    }

    #[test]
    fn the_light_place_asked_off_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_light_place(&pinned, &test_game(), LeverMode::Off),
            Err("light_place=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_light_place_line_says_what_each_mode_does() {
        assert!(light_place_on_line(LeverMode::On).starts_with("light place: on; "));
        assert!(light_place_on_line(LeverMode::Check).starts_with("light place: check; "));
    }

    #[test]
    fn the_weld_aim_asked_off_installs_nothing_and_says_so() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        assert_eq!(
            install_weld_aim(&pinned, &test_game(), LeverMode::Off),
            Err("weld_aim=off in retrofit.ini".to_owned())
        );
    }

    #[test]
    fn the_weld_aim_line_says_what_each_mode_does() {
        assert!(weld_aim_on_line(LeverMode::On).starts_with("weld aim: on; "));
        assert!(weld_aim_on_line(LeverMode::Check).starts_with("weld aim: check; "));
    }

    #[test]
    fn the_part_cull_line_says_what_each_mode_does() {
        assert!(part_cull_on_line(LeverMode::On).starts_with("part cull: on; "));
        assert!(part_cull_on_line(LeverMode::Check).starts_with("part cull: check; "));
    }

    #[test]
    fn the_trigger_walk_line_says_what_each_mode_does() {
        assert!(trigger_walk_on_line(LeverMode::On).starts_with("trigger walk: on; "));
        assert!(trigger_walk_on_line(LeverMode::Check).starts_with("trigger walk: check; "));
    }

    #[test]
    fn the_impulse_queue_line_says_what_each_mode_does() {
        assert!(impulse_queue_on_line(LeverMode::On).starts_with("impulse queue: on; "));
        assert!(impulse_queue_on_line(LeverMode::Check).starts_with("impulse queue: check; "));
    }

    #[test]
    fn the_body_index_line_says_what_each_mode_does() {
        assert!(body_index_on_line(LeverMode::On).starts_with("body index: on; "));
        assert!(body_index_on_line(LeverMode::Check).starts_with("body index: check; "));
    }
}
