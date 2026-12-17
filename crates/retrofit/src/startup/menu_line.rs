//! Retrofit's line in the main menu, above the game's own version line: its name, its version and how the physics
//! speed-up works. A test build also names whom it was made for and asks not to share it. The name comes from the
//! build's signed notice (`workshop::Binding::tester`), so a notice edited to name someone else names no one.

use retrofit_update::test_build;

use super::Game;
use crate::hooks::menu_line::{self, TestNotice};
use crate::log;
use crate::module::Pinned;

/// Puts the line into the main menu and logs whether it went in. `tester` is the name the verified binding carries.
pub fn install(pinned: &Pinned, game: &Game, tester: Option<&str>) {
    let test = test_build::IS_TEST_BUILD.then(|| TestNotice {
        recipient: tester.map(str::to_owned),
    });
    let said = said(test.as_ref());
    let installed = game
        .places
        .menu_line
        .as_ref()
        .map_err(super::missing_reason)
        .and_then(|sites| {
            // SAFETY: discovery found the sites in the loaded exe.
            unsafe { menu_line::install(pinned, &game.image, sites, test) }
                .map_err(|error| error.to_string())
        });
    log::line(&match installed {
        Ok(()) => format!(
            "main menu line: Retrofit's version and how the speed-up works{said}, over the game's version line"
        ),
        Err(why) => format!("main menu line: none, {why}"),
    });
}

// The log's note on the test notice the line shows.
fn said(test: Option<&TestNotice>) -> String {
    match test {
        None => String::new(),
        Some(TestNotice {
            recipient: Some(name),
        }) => format!(", and that this test build is {name}'s alone"),
        Some(TestNotice { recipient: None }) => {
            ", and that this is a test build (no signed notice names anyone)".to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_test_binary_has_no_menu_so_it_says_none_and_why() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        let ((), lines) =
            log::capture::lines(|| install(&pinned, &super::super::test_game(), Some("Ann")));
        assert!(
            matches!(&lines[..], [line] if line.starts_with("main menu line: none, ")),
            "{lines:?}"
        );
    }

    #[test]
    fn the_log_names_only_the_tester_the_binding_names() {
        let named = TestNotice {
            recipient: Some("Ann".to_owned()),
        };
        assert_eq!(
            said(Some(&named)),
            ", and that this test build is Ann's alone"
        );
        let unnamed = TestNotice { recipient: None };
        assert_eq!(
            said(Some(&unnamed)),
            ", and that this is a test build (no signed notice names anyone)"
        );
        assert_eq!(said(None), "");
    }
}
