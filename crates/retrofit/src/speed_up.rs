//! The player's in-game switch for the speed-ups: the "Physics speed-up (Retrofit)" row on the Gameplay page
//! (`hooks::speed_up_row`). Unlike the kill switch it works both ways, and it is kept per world (`worlds`): a world the
//! player left it off in starts off, every other world and the main menu start on. Turning the speed-ups off
//! everywhere is the MODS panel card's job.
//!
//! Each part picks up the switch at its next call:
//! - the levers behave as the game does ([`lever`]);
//! - the solver stops skipping formations at once, still answers the matrices already left unformed, and passes every
//!   other call to the game's solver; turned back on, it answers again and skipping resumes;
//! - the motor hold lets every wake through, and starts its joint history over when it comes back;
//! - a Lua state created while it is off gets no JIT; one created earlier keeps what it had.
//!
//! The kill switch overrides it: once tripped, nothing turns back on.

pub mod state;
pub mod worlds;

use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::LeverMode;
use crate::hooks::optimization::motor_wake;
use crate::{kill_switch, log};

/// Set while the player has the speed-ups off.
pub static PAUSED: AtomicBool = AtomicBool::new(false);

pub fn paused() -> bool {
    PAUSED.load(Ordering::SeqCst)
}

/// Whether the speed-ups are running: neither the player nor the kill switch has them off.
pub fn is_on() -> bool {
    !paused() && !kill_switch::tripped()
}

/// The mode a lever runs in for this call: its own, or off while the player or the kill switch has the speed-ups off.
pub fn lever(mode: LeverMode) -> LeverMode {
    if paused() {
        LeverMode::Off
    } else {
        kill_switch::lever(mode)
    }
}

/// Turns the speed-ups on or off from the row, for the current world, unless the kill switch has tripped. Returns
/// whether they are now in the requested state.
pub fn set(on: bool) -> bool {
    match switch(
        &PAUSED,
        kill_switch::tripped(),
        on,
        motor_wake::forget_joints,
    ) {
        Switched::Refused => false,
        Switched::Already => true,
        // A trip between the check and the store leaves them off regardless, so the log reports what really holds.
        Switched::Now => {
            log::line(match (on, kill_switch::tripped()) {
                (true, false) => "speed-up: on again, from the Gameplay page's row",
                (true, true) => {
                    "speed-up: turned on from the Gameplay page's row as the kill switch tripped; it stays off"
                }
                (false, _) => {
                    "speed-up: off from the Gameplay page's row, in this world; Lua states made from now on get no \
                     JIT"
                }
            });
            is_on() == on
        }
    }
}

/// Turns the speed-ups on or off as a world starts or the main menu runs (`worlds`), unless the kill switch has
/// tripped. Logs only an actual change.
fn follow_world(on: bool) {
    let switched = switch(
        &PAUSED,
        kill_switch::tripped(),
        on,
        motor_wake::forget_joints,
    );
    if switched == Switched::Now {
        log::line(if on {
            "speed-up: on, as this world or the main menu starts with it"
        } else {
            "speed-up: off in this world, as the player left it there from the Gameplay page's row"
        });
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Switched {
    /// The kill switch has tripped, and nothing turns back on.
    Refused,
    Already,
    Now,
}

// Sets `paused` to match `on` unless the kill switch has `tripped`. Turning on runs `forget` first, so the hold never
// judges a joint by what it saw before the pause.
fn switch(paused: &AtomicBool, tripped: bool, on: bool, forget: impl FnOnce()) -> Switched {
    if tripped {
        return if on {
            Switched::Refused
        } else {
            Switched::Already
        };
    }
    if paused.load(Ordering::SeqCst) != on {
        return Switched::Already;
    }
    if on {
        forget();
    }
    paused.store(!on, Ordering::SeqCst);
    Switched::Now
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn the_switch_goes_both_ways_and_forgets_the_holds_joints_only_when_turned_on() {
        let paused = AtomicBool::new(false);
        let forgot = Cell::new(0);
        let forget = || forgot.set(forgot.get() + 1);
        assert_eq!(switch(&paused, false, true, forget), Switched::Already);
        assert_eq!(switch(&paused, false, false, forget), Switched::Now);
        assert!(paused.load(Ordering::SeqCst));
        assert_eq!(switch(&paused, false, false, forget), Switched::Already);
        assert_eq!(forgot.get(), 0);
        assert_eq!(switch(&paused, false, true, forget), Switched::Now);
        assert!(!paused.load(Ordering::SeqCst));
        assert_eq!(forgot.get(), 1);
    }

    #[test]
    fn a_tripped_kill_switch_keeps_the_speed_ups_off() {
        let never = || unreachable!("nothing turns on after a trip");
        let paused = AtomicBool::new(true);
        assert_eq!(switch(&paused, true, true, never), Switched::Refused);
        assert!(paused.load(Ordering::SeqCst), "nothing changes");
        let running = AtomicBool::new(false);
        assert_eq!(switch(&running, true, false, never), Switched::Already);
        assert!(
            !running.load(Ordering::SeqCst),
            "the kill switch has them off already"
        );
    }
}
