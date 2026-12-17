//! The motor hold: its sites, the stub at activate's entry, then the setMotorVelocity sender recorder, each outcome
//! logged. The hold is independent of the solver; either runs without the other.

use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::core::PCWSTR;
use windows_sys::w;

use super::Game;
use crate::config::{self, HoldMode};
use crate::crash::Generated;
use crate::game::discover::Missing;
use crate::hooks::optimization::motor_sender::{self, Installed};
use crate::hooks::optimization::motor_wake::{self, rule};
use crate::log;
use crate::module::Pinned;

/// The standalone hold DLL from the 0.1.2 pre-release. It patches activate itself.
const STANDALONE_HOLD: &str = "vsr_hold.dll";
const STANDALONE_HOLD_W: PCWSTR = w!("vsr_hold.dll");

/// Installs the hold in the given `mode`. Returns true once it is in.
pub fn install(pinned: &Pinned, game: &Game, mode: HoldMode) -> bool {
    let dropping = match mode {
        HoldMode::On => true,
        HoldMode::Measure => false,
        HoldMode::Off => {
            log::line(&format!("hold: off (hold=off in {})", config::FILE_NAME));
            return false;
        }
    };
    if let Err(why) = game.early_for("activate's code") {
        log::line(&format!("hold: off, {why}"));
        return false;
    }
    let sites = match &game.places.hold {
        Ok(sites) => sites,
        Err(missing) => {
            log::line(&refused_line(missing, standalone_hold_loaded()));
            return false;
        }
    };
    // SAFETY: discovery found every hold place in the loaded exe before anything was patched, and the load is early,
    // so no game thread runs activate yet.
    let stub = match unsafe { motor_wake::install(pinned, &game.image, sites, dropping) } {
        Ok(stub) => stub,
        Err(error) => {
            log::line(&format!("hold: off, {error}"));
            return false;
        }
    };
    log::line(&on_line(mode));
    super::watch(Generated::ActivateStub, stub);
    log::line(&senders_line(install_senders(pinned, game)));
    true
}

fn install_senders(pinned: &Pinned, game: &Game) -> Result<Installed, String> {
    let sites = game
        .places
        .senders
        .as_ref()
        .map_err(super::missing_reason)?;
    // SAFETY: discovery found the sender places and the slots holding vf39 in the loaded exe; the load is early, so
    // no game thread calls through them yet.
    unsafe { motor_sender::install(pinned, &game.image, sites) }.map_err(|error| error.to_string())
}

fn standalone_hold_loaded() -> bool {
    // SAFETY: a lookup by name in the loader's module list; the handle is not kept.
    !unsafe { GetModuleHandleW(STANDALONE_HOLD_W) }.is_null()
}

fn refused_line(missing: &Missing, standalone_hold: bool) -> String {
    if standalone_hold && missing.activate_changed() {
        format!(
            "hold: off, {STANDALONE_HOLD} (the standalone hold) already patched activate; Retrofit has the hold built in, so \
             remove {STANDALONE_HOLD} and vsr_hold.ini from DLLModules"
        )
    } else {
        format!("hold: off, {}", super::missing_reason(missing))
    }
}

fn on_line(mode: HoldMode) -> String {
    let what = if mode == HoldMode::On {
        "a bearing or piston that stands still under an unchanged command stops waking its parts"
    } else {
        "every motor wake is judged and counted, none dropped"
    };
    format!(
        "hold: {}, activate patched: {what} (rule v4: {} ticks, d {})",
        mode.name(),
        rule::WINDOW_TICKS,
        rule::D
    )
}

fn senders_line(senders: Result<Installed, String>) -> String {
    match senders {
        Ok(Installed {
            recording,
            first_refusal: None,
            ..
        }) => format!(
            "hold: setMotorVelocity recorded in {recording} vtable slot(s): a bearing a Controller or a seat holds is \
             judged by its setpoint (rule v2)"
        ),
        Ok(Installed {
            recording,
            refused,
            first_refusal: Some((rva, error)),
        }) => format!(
            "hold: setMotorVelocity recorded in {recording} vtable slot(s); {refused} slot(s) refused, the first at \
             RVA {rva:#x} ({error}), so their bearings are judged by rule v1"
        ),
        Err(why) => format!("hold: bearings judged by rule v1 only: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::discover::Why;
    use crate::patch::slot::SwapError;

    #[test]
    fn a_patched_activate_names_the_standalone_hold_when_it_is_loaded() {
        let activate = Missing {
            what: "activate",
            why: Why::Changed(0x10d_01d0),
        };
        assert_eq!(
            refused_line(&activate, true),
            "hold: off, vsr_hold.dll (the standalone hold) already patched activate; Retrofit has the hold built in, so \
             remove vsr_hold.dll and vsr_hold.ini from DLLModules"
        );
        assert_eq!(
            refused_line(&activate, false),
            "hold: off, activate at RVA 0x10d01d0 is not the reference build's (another mod patched it, or a game \
             update changed it)"
        );
        let piston = Missing {
            what: "PistonJoint::vf27",
            why: Why::Changed(0xc8_3190),
        };
        assert_eq!(
            refused_line(&piston, true),
            "hold: off, PistonJoint::vf27 at RVA 0xc83190 is not the reference build's (another mod patched it, or a \
             game update changed it)"
        );
    }

    #[test]
    fn the_on_line_says_what_each_mode_does_with_the_rules_numbers() {
        assert_eq!(
            on_line(HoldMode::On),
            "hold: on, activate patched: a bearing or piston that stands still under an unchanged command stops \
             waking its parts (rule v4: 80 ticks, d 0.01)"
        );
        assert_eq!(
            on_line(HoldMode::Measure),
            "hold: measure, activate patched: every motor wake is judged and counted, none dropped (rule v4: 80 \
             ticks, d 0.01)"
        );
    }

    #[test]
    fn the_senders_line_tells_rule_v2_from_rule_v1() {
        assert_eq!(
            senders_line(Ok(Installed {
                recording: 1,
                refused: 0,
                first_refusal: None
            })),
            "hold: setMotorVelocity recorded in 1 vtable slot(s): a bearing a Controller or a seat holds is judged \
             by its setpoint (rule v2)"
        );
        assert_eq!(
            senders_line(Ok(Installed {
                recording: 1,
                refused: 2,
                first_refusal: Some((0x1234, SwapError::Foreign(0x7ff0)))
            })),
            "hold: setMotorVelocity recorded in 1 vtable slot(s); 2 slot(s) refused, the first at RVA 0x1234 (the \
             slot already holds 0x7ff0), so their bearings are judged by rule v1"
        );
        let missing = Missing {
            what: "SequenceController::vf39",
            why: Why::Changed(0x96_4a90),
        };
        assert_eq!(
            senders_line(Err(missing.to_string())),
            "hold: bearings judged by rule v1 only: SequenceController::vf39 at RVA 0x964a90 is not the reference \
             build's (another mod patched it, or a game update changed it)"
        );
    }
}
