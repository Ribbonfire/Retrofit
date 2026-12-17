//! The Workshop binding's kill switch in the running game. The start decides from the item's folder, under the loader
//! lock and before the game has started Steam; Steam's own answer comes once the main menu has run
//! (`workshop::confirm`). A "not subscribed" trips the switch, and so, on a test build, does another account or a
//! Steam that is not Valve's (`tester::act`). From then on the game's own code runs wherever Retrofit's did, for the
//! rest of the run.
//!
//! Parts that hold something of the game's hand it back when the switch trips ([`trip`]). Everything else reads the
//! switch at every call, the levers through [`lever`] and the rest through [`tripped`]: the outfit's detours, the map
//! editors' rows and far plane, and the Workshop pictures.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::LeverMode;
use crate::hooks::{
    maps::{big_maps, editor_play},
    optimization::{lua_jit, motor_wake, solve_mlcp},
    outfit::backpack_none,
    physics_level,
};

static TRIPPED: AtomicBool = AtomicBool::new(false);

pub fn tripped() -> bool {
    TRIPPED.load(Ordering::SeqCst)
}

/// The mode a lever runs in at this call: its own, or off once the switch has tripped.
pub fn lever(mode: LeverMode) -> LeverMode {
    if tripped() { LeverMode::Off } else { mode }
}

/// Trips the switch for the rest of the run. Each part notices at its next call; a call already inside Retrofit's code
/// finishes as it began.
pub fn trip() {
    TRIPPED.store(true, Ordering::SeqCst);
    solve_mlcp::turn_off();
    motor_wake::turn_off();
    lua_jit::turn_off();
    physics_level::give_back();
    backpack_none::give_back();
    big_maps::give_back();
    editor_play::give_back();
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    const NAME: &str =
        "kill_switch::tests::a_lever_keeps_its_mode_until_the_switch_trips_then_runs_off";
    const IN_CHILD: &str = "RETROFIT_KILL_SWITCH_TEST_CHILD";

    #[test]
    fn a_lever_keeps_its_mode_until_the_switch_trips_then_runs_off() {
        // A trip lasts for the rest of the process, which the other tests share, so the trip runs alone in a child
        // process of this test binary.
        if std::env::var_os(IN_CHILD).is_none() {
            let child = Command::new(std::env::current_exe().expect("the test binary"))
                .args(["--exact", NAME, "--test-threads=1"])
                .env(IN_CHILD, "1")
                .output()
                .expect("the child started");
            let out = String::from_utf8_lossy(&child.stdout);
            assert!(
                child.status.success() && out.contains("1 passed"),
                "the child: {}\n{out}",
                child.status
            );
            return;
        }
        for mode in [LeverMode::On, LeverMode::Check, LeverMode::Off] {
            assert_eq!(lever(mode), mode);
        }
        trip();
        assert!(tripped());
        for mode in [LeverMode::On, LeverMode::Check, LeverMode::Off] {
            assert_eq!(lever(mode), LeverMode::Off);
        }
        assert_ne!(solve_mlcp::answering(), solve_mlcp::Answering::Answers);
        assert!(!physics_level::set_kept(true));
        assert!(!physics_level::is_kept());
    }
}
