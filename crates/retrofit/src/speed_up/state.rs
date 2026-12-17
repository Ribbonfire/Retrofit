//! The physics speed-up state shown by the main menu line and the readout (`hooks::speed_up_text`): on; partial, when
//! Retrofit's solver (the main speed-up) does not answer but the rest run; or off. Nothing is shown while the MODS
//! panel card has the speed-ups out or Retrofit itself is off, since the player chose that or a notice explains it.

use std::sync::OnceLock;

use crate::hooks::optimization::solve_mlcp::{self, Answering};
use crate::kill_switch;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    On,
    Partial(Reason),
    /// The Gameplay page's row, the `-noretrofitspeedup` launch option, or the kill switch.
    Off,
}

/// Why Retrofit's solver does not answer while the other speed-ups run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The CPU lacks AVX2 or FMA3.
    Cpu,
    /// Discovery did not find the solver's places in this game build.
    GameVersion,
    /// Another module hooked the solver's slot.
    OtherMod,
    /// A panic of ours turned it off, or its slot could not be written.
    Error,
    /// `mode=verify`: the game's solver answers, ours runs beside it.
    Verify,
}

/// The speed-ups' state after startup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// The MODS panel card has them out, or Retrofit is off. The default until startup decides.
    Out,
    /// The `-noretrofitspeedup` launch option left them out for this run.
    LaunchOption,
    In,
}

static START: OnceLock<Start> = OnceLock::new();
// Why startup refused the solver, if it did.
static SOLVER_OUT: OnceLock<Reason> = OnceLock::new();

/// Records the speed-ups' state after startup. Only the first call counts.
pub fn started(start: Start) {
    let _ = START.set(start);
}

/// Records that startup refused the solver for `reason`. Only the first call counts.
pub fn solver_out(reason: Reason) {
    let _ = SOLVER_OUT.set(reason);
}

/// The current state, or None when nothing should be shown.
pub fn now() -> Option<State> {
    decide(Facts {
        start: START.get().copied().unwrap_or(Start::Out),
        off: super::paused() || kill_switch::tripped(),
        solver: solve_mlcp::answering(),
        refused: SOLVER_OUT.get().copied(),
    })
}

struct Facts {
    start: Start,
    /// The player or the kill switch has every speed-up off.
    off: bool,
    solver: Answering,
    /// Why startup refused the solver, if it did.
    refused: Option<Reason>,
}

fn decide(facts: Facts) -> Option<State> {
    match facts.start {
        Start::Out => None,
        Start::LaunchOption => Some(State::Off),
        Start::In if facts.off => Some(State::Off),
        Start::In => Some(match facts.solver {
            Answering::Answers => State::On,
            Answering::Verify => State::Partial(Reason::Verify),
            Answering::Stopped => State::Partial(Reason::Error),
            Answering::NotIn => State::Partial(facts.refused.unwrap_or(Reason::Error)),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(start: Start, off: bool, solver: Answering, refused: Option<Reason>) -> Facts {
        Facts {
            start,
            off,
            solver,
            refused,
        }
    }

    #[test]
    fn out_says_nothing_and_the_launch_option_says_off_whatever_the_solver_does() {
        for solver in [Answering::Answers, Answering::NotIn] {
            assert_eq!(decide(facts(Start::Out, false, solver, None)), None);
            assert_eq!(
                decide(facts(Start::LaunchOption, false, solver, None)),
                Some(State::Off)
            );
        }
    }

    #[test]
    fn the_players_row_or_the_kill_switch_turn_it_off_before_the_solver_is_asked() {
        assert_eq!(
            decide(facts(Start::In, true, Answering::Answers, None)),
            Some(State::Off)
        );
        assert_eq!(
            decide(facts(Start::In, true, Answering::NotIn, Some(Reason::Cpu))),
            Some(State::Off)
        );
    }

    #[test]
    fn a_solver_that_does_not_answer_makes_it_partial_with_its_reason() {
        let cases = [
            (Answering::Answers, None, State::On),
            (Answering::Verify, None, State::Partial(Reason::Verify)),
            (Answering::Stopped, None, State::Partial(Reason::Error)),
            (
                Answering::NotIn,
                Some(Reason::Cpu),
                State::Partial(Reason::Cpu),
            ),
            (
                Answering::NotIn,
                Some(Reason::OtherMod),
                State::Partial(Reason::OtherMod),
            ),
            (Answering::NotIn, None, State::Partial(Reason::Error)),
        ];
        for (solver, refused, state) in cases {
            assert_eq!(
                decide(facts(Start::In, false, solver, refused)),
                Some(state),
                "{solver:?} {refused:?}"
            );
        }
    }
}
