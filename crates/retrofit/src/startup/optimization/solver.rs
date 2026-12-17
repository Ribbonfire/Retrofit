//! The physics solver: the solveMLCP slot, full mode's code patches and the two levers of its J-form path, each
//! logged.

use std::mem;

use retrofit_mlcp::Avx2Fma;

use super::{Game, module_file_name, stack, watch};
use crate::config::{Config, SolverMode};
use crate::crash::Generated;
use crate::game::build::FullModeSites;
use crate::game::bullet::SolveMlcpFn;
use crate::game::discover::{Missing, Why};
use crate::game::image::Image;
use crate::hooks::optimization::solve_mlcp::{self, JLevers};
use crate::hooks::optimization::{copy_upper, formation};
use crate::late_load::LoadTime;
use crate::module::Pinned;
use crate::notice::{self, Notice};
use crate::speed_up::state::{self, Reason};
use crate::{log, stats};

/// Installs the solver in solveMLCP's slot, plus the two levers of the J-form path (the body-space solve and the
/// split), which run only on mode=full's J-form path. The levers' modes go into `levers` once they are in, and their
/// log lines are written even when the solver stays out: if another module hooked the slot first, all three are
/// logged as off. Returns the solver's mode and, for a refusal the player can act on, its notice.
pub fn install(
    pinned: &Pinned,
    game: &Game,
    config: &Config,
    levers: &mut stats::Levers,
) -> (Option<SolverMode>, Option<Notice>) {
    let mut solver = None;
    let mut j_path = false;
    let mut problem = None;
    match check_solver(game) {
        Ok(site) => {
            let (mode, refusal) =
                mode_to_run(config.solver_mode, game.load, site.full_mode.is_some());
            if let Some(reason) = refusal {
                log::line(&safe_instead_line(reason));
            }
            let j_levers = JLevers {
                split: config.split,
                body: config.body,
            };
            if install_solver(pinned, &site, mode, j_levers) {
                j_path = match (mode, site.full_mode) {
                    (SolverMode::Full, Some(sites)) => {
                        install_full_patches(pinned, &game.image, &site, sites)
                    }
                    _ => false,
                };
                solver = Some(mode);
            }
        }
        Err(notice) => problem = notice,
    }
    levers.body = stack::body(config.body, j_path);
    levers.split = stack::split(config.split, j_path);
    (solver, problem)
}

// Why a requested full mode runs as safe mode instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoFullMode {
    LateLoad,
    PlacesMissing,
}

// The mode the solver runs in, and why it differs from the one requested. Full mode patches code, which needs an
// early load and every one of its places; safe mode, the fallback, needs only the slot.
fn mode_to_run(
    requested: SolverMode,
    load: LoadTime,
    full_mode_found: bool,
) -> (SolverMode, Option<NoFullMode>) {
    let refusal = match (requested, load, full_mode_found) {
        (SolverMode::Full, LoadTime::Late, _) => NoFullMode::LateLoad,
        (SolverMode::Full, LoadTime::Early, false) => NoFullMode::PlacesMissing,
        (mode, _, _) => return (mode, None),
    };
    (SolverMode::Safe, Some(refusal))
}

fn safe_instead_line(reason: NoFullMode) -> String {
    let why = match reason {
        NoFullMode::LateLoad => "needs code patches, which a late load cannot make",
        NoFullMode::PlacesMissing => "needs its places, and discovery did not find them all",
    };
    format!("solver: mode=full {why}: mode=safe instead")
}

// Where the solveMLCP hook and full mode's patches go, once every check has passed.
struct SolverSite {
    cpu: Avx2Fma,
    /// btDantzigSolver's vtable.
    vtable: usize,
    slot: *mut usize,
    original: SolveMlcpFn,
    /// Full mode's places, if discovery found them all.
    full_mode: Option<&'static FullModeSites>,
}

// Checks that the CPU and discovery's results allow the solver. Each refusal is logged and, when the player can act
// on it, comes with a notice. Nothing is written to the game.
fn check_solver(game: &Game) -> Result<SolverSite, Option<Notice>> {
    let Some(cpu) = Avx2Fma::detect() else {
        log::line("solver: off, this CPU lacks AVX2 or FMA");
        state::solver_out(Reason::Cpu);
        return Err(None);
    };
    let places = match &game.places.solver {
        Ok(places) => places,
        Err(missing) => {
            log::line(&solver_missing_line(missing));
            let notice = notice::solver_missing(missing, game.known_build);
            state::solver_out(refused_for(&notice));
            return Err(Some(notice));
        }
    };
    let full_mode = game.places.full_mode.as_ref();
    log::line(&solver_found_line(places.slot_rva, full_mode.err()));
    let (Some(vtable), Some(slot), Some(original)) = (
        game.image.address(places.vtable_rva),
        game.image.address(places.slot_rva),
        game.image.address(places.solve_mlcp_rva),
    ) else {
        log::line(
            "solver: off, the vtable, solveMLCP slot or function found lies outside the exe's image",
        );
        state::solver_out(Reason::GameVersion);
        return Err(None);
    };
    // SAFETY: discovery found this address in the slot, with the reference build's body, so it is the game's
    // solveMLCP and has its signature.
    let original = unsafe { mem::transmute::<*const u8, SolveMlcpFn>(original) };
    Ok(SolverSite {
        cpu,
        vtable: vtable as usize,
        slot: slot.cast_mut().cast(),
        original,
        full_mode: full_mode.ok(),
    })
}

fn solver_found_line(slot_rva: u32, full_mode: Option<&Missing>) -> String {
    let full_mode = full_mode.map_or_else(String::new, |missing| {
        format!("; full mode's places not found: {missing}")
    });
    format!("solver: solveMLCP slot at RVA {slot_rva:#x}{full_mode}")
}

// The reason the menu line and the readout give when discovery did not find the solver, matching its notice.
fn refused_for(notice: &Notice) -> Reason {
    match notice {
        Notice::AnotherMod => Reason::OtherMod,
        _ => Reason::GameVersion,
    }
}

// The solver's refusal line, naming the module that hooked solveMLCP's slot, if one did.
fn solver_missing_line(missing: &Missing) -> String {
    match missing.why {
        Why::SlotHolds(found) => {
            let owner = usize::try_from(found).ok().and_then(module_file_name);
            hooked_slot_line(owner.as_deref(), found)
        }
        _ => format!("solver: off, {missing}"),
    }
}

// The line for a solveMLCP slot pointing outside the exe, at `found`; `owner` is the module containing it, if any.
fn hooked_slot_line(owner: Option<&str>, found: u64) -> String {
    match owner {
        Some(owner) => format!(
            "solver: off, {owner} already hooked solveMLCP (the slot holds {found:#x}); Retrofit does not hook over it"
        ),
        None => {
            format!("solver: off, the solveMLCP slot holds {found:#x}, outside any loaded module")
        }
    }
}

fn install_solver(pinned: &Pinned, site: &SolverSite, mode: SolverMode, levers: JLevers) -> bool {
    // SAFETY: check_solver took the slot from discovery, and it holds the game's solveMLCP, `original`.
    let installed =
        unsafe { solve_mlcp::install(pinned, site.slot, site.original, site.cpu, mode, levers) };
    match installed {
        Ok(()) => {
            log::line(&solver_on_line(mode));
            true
        }
        Err(error) => {
            log::line(&format!("solver: off, {error}"));
            state::solver_out(Reason::Error);
            false
        }
    }
}

fn solver_on_line(mode: SolverMode) -> String {
    let what = match mode {
        SolverMode::Full => {
            "ours answers solveMLCP from the J-form wherever A's formation was skipped, and on the game's A elsewhere"
        }
        SolverMode::Safe => {
            "our exact solve answers solveMLCP; the game's solver takes the calls ours refuses"
        }
        SolverMode::Verify => {
            "the game's solver answers solveMLCP; ours runs beside it and is compared"
        }
    };
    format!("solver: on, mode={}: {what}", mode.name())
}

// The copy patch goes in before the formation patch, so no formation is skipped before its copy can be. If either
// fails, the game keeps forming A and every call takes the safe path. Returns true once both are in, which opens the
// J-form path.
fn install_full_patches(
    pinned: &Pinned,
    image: &Image,
    site: &SolverSite,
    sites: &FullModeSites,
) -> bool {
    let keeps_formation = "full mode keeps the game's formation, so every call takes the safe path";
    // SAFETY: full mode runs only when discovery found all its places in the loaded exe before anything was patched,
    // and only on an early load (mode_to_run), so no game thread runs the patched code yet.
    if let Err(error) = unsafe { copy_upper::install(pinned, image, sites) } {
        log::line(&format!("solver: {error}; {keeps_formation}"));
        return false;
    }
    let target = formation::CallTarget {
        vtable: site.vtable,
        slot: site.slot as usize,
        detour: solve_mlcp::detour_address(),
    };
    // SAFETY: as above. The target is the verified vtable and its slot, which install_solver pointed at the detour.
    let thunk = match unsafe { formation::install(pinned, image, sites, target) } {
        Ok(thunk) => thunk,
        Err(error) => {
            log::line(&format!("solver: {error}; {keeps_formation}"));
            return false;
        }
    };
    log::line(
        "solver: createMLCPFast patched: A's formation and its copy are skipped wherever the J-form answers the call",
    );
    watch(Generated::FormationThunk, thunk);
    true
}

#[cfg(test)]
mod tests {
    use super::super::test_game;
    use super::*;
    use crate::config::LeverMode;
    use crate::module;

    #[test]
    fn the_j_form_levers_say_they_are_off_when_the_solver_did_not_go_in() {
        let pinned = module::pin_self().expect("the test binary pins itself");
        let config = Config {
            body: LeverMode::Check,
            split: LeverMode::On,
            ..Config::default()
        };
        let mut levers = stats::Levers::default();
        // The test binary has no solveMLCP slot, like a game build Retrofit was not made against.
        let (installed, lines) =
            log::capture::lines(|| install(&pinned, &test_game(), &config, &mut levers));
        let problem = Avx2Fma::detect().map(|_| Notice::NewGame);
        assert_eq!(installed, (None, problem));
        assert_eq!((levers.body, levers.split), (None, None));
        for line in [
            "body: off, it needs mode=full's J-form path (body=check asked)",
            "split: off, it needs mode=full's J-form path (split=on asked)",
        ] {
            assert!(lines.iter().any(|logged| logged == line), "{lines:?}");
        }
    }

    #[test]
    fn a_hooked_slot_names_the_module_holding_it_or_nothing() {
        assert_eq!(
            hooked_slot_line(Some("FastPhysics.dll"), 0x7ff8_0000_1000),
            "solver: off, FastPhysics.dll already hooked solveMLCP (the slot holds 0x7ff800001000); Retrofit does not \
             hook over it"
        );
        assert_eq!(
            hooked_slot_line(None, 0),
            "solver: off, the solveMLCP slot holds 0x0, outside any loaded module"
        );
    }

    const FORMATION_CHANGED: Missing = Missing {
        what: "createMLCPFast",
        why: Why::Changed(0x112_b560),
    };

    #[test]
    fn the_solver_line_gives_the_slot_and_what_full_mode_lacks() {
        assert_eq!(
            solver_found_line(0x160_d398, None),
            "solver: solveMLCP slot at RVA 0x160d398"
        );
        assert_eq!(
            solver_found_line(0x160_d398, Some(&FORMATION_CHANGED)),
            "solver: solveMLCP slot at RVA 0x160d398; full mode's places not found: createMLCPFast at RVA 0x112b560 \
             is not the reference build's (another mod patched it, or a game update changed it)"
        );
        assert_eq!(
            solver_missing_line(&FORMATION_CHANGED),
            "solver: off, createMLCPFast at RVA 0x112b560 is not the reference build's (another mod patched it, or a \
             game update changed it)"
        );
    }

    #[test]
    fn the_on_line_names_the_mode_as_the_ini_spells_it() {
        assert_eq!(
            solver_on_line(SolverMode::Full),
            "solver: on, mode=full: ours answers solveMLCP from the J-form wherever A's formation was skipped, and on \
             the game's A elsewhere"
        );
        assert_eq!(
            solver_on_line(SolverMode::Safe),
            "solver: on, mode=safe: our exact solve answers solveMLCP; the game's solver takes the calls ours refuses"
        );
        assert!(solver_on_line(SolverMode::Verify).starts_with("solver: on, mode=verify: "));
    }

    #[test]
    fn safe_and_verify_run_as_asked_whatever_the_load_and_the_places() {
        for mode in [SolverMode::Safe, SolverMode::Verify] {
            for load in [LoadTime::Early, LoadTime::Late] {
                for found in [true, false] {
                    assert_eq!(mode_to_run(mode, load, found), (mode, None));
                }
            }
        }
    }

    #[test]
    fn full_mode_needs_an_early_load_and_its_places_or_runs_as_safe() {
        assert_eq!(
            mode_to_run(SolverMode::Full, LoadTime::Early, true),
            (SolverMode::Full, None)
        );
        assert_eq!(
            mode_to_run(SolverMode::Full, LoadTime::Early, false),
            (SolverMode::Safe, Some(NoFullMode::PlacesMissing))
        );
        for found in [true, false] {
            assert_eq!(
                mode_to_run(SolverMode::Full, LoadTime::Late, found),
                (SolverMode::Safe, Some(NoFullMode::LateLoad))
            );
        }
    }

    #[test]
    fn the_safe_instead_line_says_why() {
        assert_eq!(
            safe_instead_line(NoFullMode::LateLoad),
            "solver: mode=full needs code patches, which a late load cannot make: mode=safe instead"
        );
        assert_eq!(
            safe_instead_line(NoFullMode::PlacesMissing),
            "solver: mode=full needs its places, and discovery did not find them all: mode=safe instead"
        );
    }
}
