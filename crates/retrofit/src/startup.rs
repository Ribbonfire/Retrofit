//! Startup: what Retrofit installs when the DLL attaches to the game, in order, and the log line for each decision.

use std::ops::Range;
use std::path::Path;
use std::ptr;
use std::time::Instant;

use retrofit_update::abi::Started;
use retrofit_update::{layout, predecessor};

use self::discovery::{Game, discover_game, missing_reason, module_file_name};
use crate::config::LaunchOption;
use crate::crash::Generated;
use crate::features::Part;
use crate::game::image::Image;
use crate::hooks::{main_menu, part_switches};
use crate::module::Pinned;
use crate::notice::Notice;
use crate::speed_up::state as speed_up_state;
use crate::{config, crash, log, module, stats, trial, update, workshop};

mod client_page;
mod discovery;
mod level;
mod maps;
mod menu_line;
mod mods_menu;
mod notices;
mod optimization;
mod outfit;
mod readout;
mod speed_up;

#[cfg(test)]
use self::discovery::test_game;

/// Runs Retrofit's startup. `started.modules_dir` is the loader's `DLLModules` folder (its `Retrofit` subfolder holds
/// the settings and the log); `started.version_dir` is this version's folder, with its crash marker and trial count.
pub fn run(started: &Started) {
    let began = Instant::now();
    // The loader starts the core only inside the game, so the other tools in Release\ never overwrite the game's log.
    // The check is for a core loaded some other way.
    let Some(exe) = layout::module_file(ptr::null_mut()) else {
        return;
    };
    if !layout::is_game_exe(&exe) {
        return;
    }
    crash::record_panics();
    let dir = &started.modules_dir;
    log::open(&layout::folder(dir));
    log::line(&format!(
        "Retrofit {} in {} (process {})",
        env!("CARGO_PKG_VERSION"),
        exe.display(),
        std::process::id()
    ));
    for line in &started.notes {
        log::line(line);
    }
    trial::begin(&started.version_dir);
    if !(install(started, began) && main_menu::is_hooked()) {
        trial::take_back();
    }
}

// Installs whatever the player's settings and the Workshop binding allow. False when Retrofit stays off.
fn install(started: &Started, began: Instant) -> bool {
    let dir = &started.modules_dir;
    let ini = layout::ini_path(dir);
    let loaded = config::load(&ini);
    for note in &loaded.notes {
        log::line(note);
    }
    let config = loaded.config;
    let option = config::launch_option(std::env::args_os());
    if option == LaunchOption::Off {
        log::line(&format!(
            "off: the {} launch option",
            config::NO_RETROFIT_OPTION
        ));
        return false;
    }
    if !config.enabled {
        log::line(&format!("off: enabled=0 in {}", config::FILE_NAME));
        return false;
    }
    // Pinned before any thread of ours starts: each runs code from this DLL.
    let pinned = match module::pin_self() {
        Ok(pinned) => pinned,
        Err(error) => {
            log::line(&format!(
                "off: the DLL could not pin itself in memory ({error})"
            ));
            return false;
        }
    };
    let (binding, line) = workshop::check(dir);
    log::line(&line);
    notices::forget_outdated(&started.notes, &started.version_dir);
    // VSRCore, Retrofit's former name, hooks the same places, so nothing of ours goes in beside it.
    let predecessor = dir.join(predecessor::LOADER).is_file();
    if predecessor {
        log::line(&format!(
            r"off: DLLModules\{} is VSRCore, Retrofit's former name; the Retrofit setup removes it",
            predecessor::LOADER
        ));
    }
    // Before the crash-marker check, so a version kept off by its marker can still be replaced by a fixed one.
    // Without the Workshop item Retrofit stays off and so does its updater, whatever update_source says.
    let updating = !predecessor
        && binding.updates()
        && update::spawn(started, config.auto_update, config.update_source, &pinned);
    if let Some(fault) = crash::left_in(&started.version_dir) {
        log::line(&format!(
            "off: the last session faulted in Retrofit's code ({fault}); delete {} to turn Retrofit back on",
            started.version_dir.join(crash::MARKER_FILE_NAME).display()
        ));
        notices::fault_once(&pinned, &started.version_dir, updating);
        return false;
    }
    #[cfg_attr(not(feature = "forced-fault"), expect(unused_variables))]
    let watching = watch_own_faults(&started.version_dir, &pinned);
    #[cfg(feature = "forced-fault")]
    log::line(crash::forced::arm(watching, &pinned));

    // Discovery reads the original bytes, so it runs before anything is patched.
    let game = discover_game();
    let off = predecessor
        .then_some(Notice::Predecessor)
        .or_else(|| binding.notice());
    if let Some(off) = off {
        // Retrofit stays off: only the notice explaining why and the menu line go in. An updater still runs for a
        // copy the item's list left out, and the notice reports what it stages.
        if let Some(game) = game {
            menu_line::install(&pinned, &game, binding.tester());
            notices::at_menu(&pinned, &game, Some(off), &started.version_dir, updating);
        }
        return false;
    }
    // The folder's binding is enough to go on. Steam answers once the game has initialized it, and "not subscribed"
    // takes back everything installed below (`kill_switch`).
    let confirming = workshop::confirm(began, &pinned, &binding);
    let start = if !config.part_on(Part::Optimization) {
        log::line(&Part::Optimization.off_line(config::FILE_NAME));
        speed_up_state::Start::Out
    } else if option == LaunchOption::NoSpeedUps {
        log::line(&no_speed_ups_line());
        speed_up_state::Start::LaunchOption
    } else {
        speed_up_state::Start::In
    };
    speed_up_state::started(start);
    let speed_ups = start == speed_up_state::Start::In;
    if speed_ups {
        if config.lua_jit {
            optimization::lua_jit::install(&pinned);
        } else {
            log::line(&format!(
                "lua JIT: off (lua_jit=0 in {})",
                config::FILE_NAME
            ));
        }
    }
    let mut solver = None;
    let mut hold = None;
    let mut levers = stats::Levers::default();
    let mut level = false;
    let mut speed_up_row = false;
    if let Some(game) = game {
        let mut problem = None;
        if speed_ups {
            (solver, problem) = optimization::solver::install(&pinned, &game, &config, &mut levers);
            levers.manifolds = optimization::stack::manifolds(&pinned, &game, config.manifolds);
            levers.tree_pairs = optimization::stack::tree_pairs(&pinned, &game, config.tree_pairs);
            levers.trigger_contacts =
                optimization::stack::trigger_contacts(&pinned, &game, config.trigger_contacts);
            levers.trigger_pairs =
                optimization::stack::trigger_pairs(&pinned, &game, config.trigger_pairs);
            levers.body_index = optimization::stack::body_index(&pinned, &game, config.body_index);
            levers.impulse_queue =
                optimization::stack::impulse_queue(&pinned, &game, config.impulse_queue);
            levers.trigger_walk = optimization::stack::trigger_walk(
                &pinned,
                &game,
                config.trigger_walk,
                levers.trigger_pairs,
            );
            levers.trigger_once =
                optimization::stack::trigger_once(&pinned, &game, config.trigger_once);
            levers.part_cull = optimization::stack::part_cull(&pinned, &game, config.part_cull);
            levers.buoyancy = optimization::stack::buoyancy(&pinned, &game, config.buoyancy);
            levers.tree_insert =
                optimization::stack::tree_insert(&pinned, &game, config.tree_insert);
            levers.sensor_keep =
                optimization::stack::sensor_keep(&pinned, &game, config.sensor_keep);
            levers.lift_aim = optimization::stack::lift_aim(&pinned, &game, config.lift_aim);
            levers.lift_place = optimization::stack::lift_place(&pinned, &game, config.lift_place);
            levers.ignored_touch =
                optimization::stack::ignored_touch(&pinned, &game, config.ignored_touch);
            levers.cell_search =
                optimization::stack::cell_search(&pinned, &game, config.cell_search);
            levers.thruster_ray =
                optimization::stack::thruster_ray(&pinned, &game, config.thruster_ray);
            levers.texture_mark =
                optimization::stack::texture_mark(&pinned, &game, config.texture_mark);
            levers.light_place =
                optimization::stack::light_place(&pinned, &game, config.light_place);
            levers.weld_aim = optimization::stack::weld_aim(&pinned, &game, config.weld_aim);
            levers.row_solve = optimization::stack::row_solve(&pinned, &game, config.row_solve);
            hold = optimization::hold::install(&pinned, &game, config.hold).then_some(config.hold);
            speed_up_row = speed_up::install_row(&pinned, &game, &ini);
        }
        // The launch option leaves out only the speed-ups; turning the Optimization part off also drops the physics
        // level and its row.
        level = config.part_on(Part::Optimization)
            && level::install(&pinned, &game, config.physics_level, &ini);
        let readout_in = readout::install(&pinned, &game, config.performance_readout, &ini);
        if config.part_on(Part::Optimization) {
            let outfit_on = config.part_on(Part::Outfit);
            client_page::install(&pinned, &game, readout_in, outfit_on, &ini, dir);
        }
        if config.part_on(Part::Outfit) {
            outfit::install(&pinned, &game, &config, dir, &ini);
        } else {
            log::line(&Part::Outfit.off_line(config::FILE_NAME));
        }
        if config.part_on(Part::Maps) {
            maps::install(&pinned, &game, &config, dir);
        } else {
            log::line(&Part::Maps.off_line(config::FILE_NAME));
        }
        menu_line::install(&pinned, &game, binding.tester());
        part_switches::begin(&config, ini.clone());
        // Before the menu's first update, which makes the buttons.
        let offered = mods_menu::install(&pinned, &game, dir)
            .then(|| update::retry::offer(&started.version_dir))
            .flatten();
        notices::at_menu(
            &pinned,
            &game,
            notices::running_notice(problem, &started.notes, offered),
            &started.version_dir,
            updating || confirming || offered.is_some(),
        );
        // A start can go straight into a world (the game's -open option), and then the menu never ends the trial.
        // The speed-up row also learns here which world starts.
        if updating || trial::is_on() || speed_up_row {
            let worlds_seen = notices::in_worlds(&pinned, &game, updating);
            if speed_up_row {
                speed_up::say_kept(&game, worlds_seen);
            }
        }
    }
    log::spawn_stats_writer(solver, hold, levers, level);
    true
}

// The log line for `-noretrofitspeedup`: what it leaves out and what still runs. Another DLL mod's changes to the
// same code are not Retrofit's to suppress; with Retrofit's own out of the way, they may go in.
fn no_speed_ups_line() -> String {
    let settings = Part::Optimization.settings().iter().copied();
    // The launch option leaves the physics level alone.
    let out: Vec<&str> = settings
        .filter(|&setting| setting != "physics_level")
        .collect();
    format!(
        "speed-ups: off, the {} launch option: {} stay out; the rest of Retrofit runs",
        config::NO_SPEED_UP_OPTION,
        out.join(", ")
    )
}

// Adds generated `code` to the fault watch and logs the result.
fn watch(piece: Generated, code: Range<usize>) {
    let start = code.start;
    let watched = crash::watch_generated(piece, code);
    log::line(&watch_line(piece, start, watched));
}

fn watch_line(piece: Generated, start: usize, watched: bool) -> String {
    let state = if watched { "watched" } else { "not watched" };
    format!("fault watch: the {} at {start:#x} is {state}", piece.name())
}

// Installs the record-only fault handler over this DLL's code. Returns whether it is in.
fn watch_own_faults(dir: &Path, pinned: &Pinned) -> bool {
    let start = pinned.base();
    // SAFETY: the base of this DLL, which is pinned, so its headers stay mapped for the life of the process.
    let image = unsafe { Image::loaded(start as *const u8) };
    let Some(identity) = image.and_then(|image| image.identity()) else {
        log::line("fault watch: off, the DLL's own headers could not be read");
        return false;
    };
    let code = start..start + identity.size_of_image as usize;
    let watching = crash::watch_faults(code, crash::MarkerPath::in_dir(dir), pinned);
    if watching {
        log::line(&format!(
            "fault watch: on; after a fault in Retrofit's code, which leaves {}, the next start runs the version \
             before this one, or none without it",
            crash::MARKER_FILE_NAME
        ));
    } else {
        log::line("fault watch: off, Windows refused the exception handler");
    }
    watching
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_no_speed_up_line_starts_as_the_readme_quotes_it() {
        assert!(
            no_speed_ups_line().starts_with("speed-ups: off, the -noretrofitspeedup launch option"),
            "{}",
            no_speed_ups_line()
        );
        let line = no_speed_ups_line();
        assert!(line.contains(": mode, body, split, manifolds, "), "{line}");
        assert!(line.ends_with(", hold, lua_jit stay out; the rest of Retrofit runs"));
    }

    #[test]
    fn the_thunk_line_says_where_it_is_and_whether_it_is_watched() {
        assert_eq!(
            watch_line(Generated::FormationThunk, 0x1_4c00_0000, true),
            "fault watch: the formation thunk at 0x14c000000 is watched"
        );
        assert_eq!(
            watch_line(Generated::ActivateStub, 0x1_4c00_0000, false),
            "fault watch: the activate stub at 0x14c000000 is not watched"
        );
    }
}
