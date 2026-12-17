//! Messages Retrofit shows the player through the game's own popups in the main menu (`hooks::popup`) and the alert
//! line in a world (`hooks::alert`).
//!
//! At startup at most one notice is shown: an off state the player can act on outranks an event, and among equals the
//! first one found wins. Later notices report what the updater found while the game runs. A downloaded update shows
//! in a world's alert line or on the next visit to the main menu, whichever comes first; one that needs a new setup
//! shows only at the main menu.

mod text;

use std::ffi::{CStr, CString};

use retrofit_update::start_note::{self, Arrival};
use retrofit_update::version::Version;

use crate::game::discover::{Missing, Why};
use crate::hooks::outbox::{Message, OUTBOX, Outbox, Shown, Waits};
use crate::{language, page};

/// Caption of the main menu button that retries a version, also quoted by the popups. English in every language, like
/// the MODS button.
pub const RETRY_BUTTON: &CStr = c"RETRY UPDATE";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// The build's Workshop item is not on disk.
    NotSubscribed,
    /// Steam's copy of the item is on disk and fails the check.
    Refused,
    /// The test build's signed tester notice is missing, unsigned or for another item.
    NoTester,
    /// The test build was made for a different Steam account than the one the game runs on.
    OtherAccount,
    /// The Steam the game talks to is not Valve's: an emulator answers for any account.
    SteamNotValve,
    /// The test build's Workshop item lists who may run it, and the tester's account is not on the list.
    NotListed,
    /// VSRCore, this mod's name until 0.5.4, is still in `DLLModules` (`retrofit_update::predecessor`).
    Predecessor,
    /// The crash marker of `version` keeps it off, and there is no version to fall back to.
    FaultOff { version: Version },
    /// The solver's patch sites were not found in a game build Retrofit was not made for.
    NewGame,
    /// Another module holds a patch site the solver needs.
    AnotherMod,
    /// The loader starts `to` for the first time.
    Updated { to: Version },
    /// `failed` was rolled back to `running` at this start.
    GaveWay { failed: Version, running: Version },
    /// The game never reached its main menu with `failed`, which was rolled back to `running` at this start; the
    /// main menu's retry button starts it again (`update::retry`).
    Stalled { failed: Version, running: Version },
    /// The player asked to retry `version`: it runs from the next start, with `running` to fall back to.
    Retrying { version: Version, running: Version },
    /// `version` could not be put back in place for a retry.
    NotRetried { version: Version },
    /// The updater staged `version` while the game runs; it runs from the next start.
    Downloaded { version: Version },
    /// The updater found `version`, built for a different loader, which only a new setup installs; `running` stays.
    NeedsSetup { version: Version, running: Version },
    /// The Workshop item has had a newer version for an hour and Steam has not downloaded it (`update::behind`).
    SteamBehind,
}

impl Notice {
    /// The text in the language folder `language` (English for an unknown one); `None` when it does not fit the
    /// plain popup.
    pub fn message(self, language: Option<&str>) -> Option<CString> {
        popup_words(text::fill(self, language))
    }

    /// The text for the game's YES/NO popup that offers to open Retrofit's page, in the language folder `language`
    /// (English for an unknown one). Only notices about a released version have one, and only when this build has a
    /// page.
    pub fn question(self, language: Option<&str>) -> Option<CString> {
        page::url()?;
        popup_words(text::fill_question(self, language)?)
    }

    /// The line for a world's alert, in the language folder `language` (English for an unknown one). Only a
    /// downloaded update has one, and `None` when it does not fit the line.
    pub fn alert(self, language: Option<&str>) -> Option<CString> {
        let line = text::alert_line(self, language)?;
        if !text::fits_alert(&line) {
            return None;
        }
        CString::new(line).ok()
    }

    /// The notice's name in the log.
    pub fn name(self) -> &'static str {
        match self {
            Self::NotSubscribed => "not subscribed",
            Self::Refused => "Steam's copy refused",
            Self::NoTester => "no tester named",
            Self::OtherAccount => "another Steam account",
            Self::SteamNotValve => "Steam not Valve's",
            Self::NotListed => "not on the access list",
            Self::Predecessor => "VSRCore still installed",
            Self::FaultOff { .. } => "off after a fault",
            Self::NewGame => "game version new to Retrofit",
            Self::AnotherMod => "another mod in the solver's way",
            Self::Updated { .. } => "updated",
            Self::GaveWay { .. } => "update gave way",
            Self::Stalled { .. } => "update gave way, and can be tried again",
            Self::Retrying { .. } => "update tried again",
            Self::NotRetried { .. } => "update not tried again",
            Self::Downloaded { .. } => "update downloaded",
            Self::NeedsSetup { .. } => "update needs a new setup",
            Self::SteamBehind => "Steam behind the Workshop",
        }
    }
}

/// Queues `notice` for the player in the game's language: for the main menu's popup, and for a world's alert line
/// when it has one. `shown` runs once the player has seen it. Returns the log line either way.
pub fn post(notice: Notice, shown: Option<Shown>) -> Result<String, String> {
    let language = language::saved();
    let name = notice.name();
    let Some(popup) = notice.message(language.as_deref()) else {
        return Err(format!(
            "notice: {name} not shown, its words do not fit the game's popup"
        ));
    };
    let message = Message {
        popup,
        question: notice.question(language.as_deref()),
        alert: notice.alert(language.as_deref()),
        shown,
    };
    match OUTBOX.post(message) {
        Ok(Waits::Menu) => Ok(format!(
            "menu notice: {name}, shown a second into a visit of the main menu"
        )),
        Ok(Waits::World) => Ok(format!(
            "world notice: {name}, shown in a world's alert line three seconds after its loading screen lifts"
        )),
        Ok(Waits::Either) => Ok(format!(
            "notice: {name}, shown in a world's alert line or at the main menu, whichever comes first"
        )),
        Err(why) => Err(format!("notice: {name} not shown, {why}")),
    }
}

/// Replaces the text of `said`, still waiting in `outbox`, with that of `now`.
pub fn correct(outbox: &Outbox, said: Notice, now: Notice) {
    let language = language::saved();
    let words = |notice: Notice| notice.message(language.as_deref());
    if let (Some(said), Some(words)) = (words(said), words(now)) {
        outbox.reword(&said, words, now.question(language.as_deref()));
    }
}

/// `text` for the plain popup; `None` when it does not fit.
pub fn popup_words(text: String) -> Option<CString> {
    if !text::fits(&text) {
        return None;
    }
    CString::new(text).ok()
}

/// The notice for what the loader's `notes` report about this start of `running`. `offered` is the version the main
/// menu's retry button would start.
pub fn event(notes: &[String], running: Version, offered: Option<Version>) -> Option<Notice> {
    match start_note::arrival_in(notes)? {
        Arrival::New => Some(Notice::Updated { to: running }),
        Arrival::BackFrom { failed, .. } if offered == Some(failed) => {
            Some(Notice::Stalled { failed, running })
        }
        Arrival::BackFrom { failed, .. } => Some(Notice::GaveWay { failed, running }),
        Arrival::Running => None,
    }
}

/// The notice for the solver's patch sites not being found. A hook from another module identifies itself. On a build
/// Retrofit was made for, whose bytes it knows, any difference was made in memory, so also by another module.
/// Anything else means a game update.
pub fn solver_missing(missing: &Missing, known_build: bool) -> Notice {
    match missing.why {
        Why::SlotHolds(_) | Why::BranchOut { .. } => Notice::AnotherMod,
        _ if known_build => Notice::AnotherMod,
        _ => Notice::NewGame,
    }
}

#[cfg(test)]
mod tests {
    use retrofit_update::slots::GaveWay;

    use super::*;

    fn version(text: &str) -> Version {
        text.parse().expect("a version")
    }

    fn note(arrival: Arrival) -> Vec<String> {
        vec![
            "loader: slots.txt read".to_owned(),
            start_note::line("0.4.0", version("0.4.1"), arrival),
        ]
    }

    #[test]
    fn a_first_start_says_updated_and_a_version_that_gave_way_says_so() {
        let running = version("0.4.1");
        assert_eq!(
            event(&note(Arrival::New), running, None),
            Some(Notice::Updated { to: running })
        );
        for why in [
            GaveWay::Crashed,
            GaveWay::Damaged,
            GaveWay::Stalled,
            GaveWay::Refused,
        ] {
            let failed = version("0.4.2");
            assert_eq!(
                event(&note(Arrival::BackFrom { failed, why }), running, None),
                Some(Notice::GaveWay { failed, running })
            );
            assert_eq!(
                event(
                    &note(Arrival::BackFrom { failed, why }),
                    running,
                    Some(failed)
                ),
                Some(Notice::Stalled { failed, running })
            );
            assert_eq!(
                event(
                    &note(Arrival::BackFrom { failed, why }),
                    running,
                    Some(running)
                ),
                Some(Notice::GaveWay { failed, running }),
                "another version is offered"
            );
        }
    }

    #[test]
    fn an_unchanged_version_and_no_loader_note_say_nothing() {
        let running = version("0.4.1");
        assert_eq!(event(&note(Arrival::Running), running, Some(running)), None);
        assert_eq!(
            event(&["loader: slots.txt read".to_owned()], running, None),
            None
        );
        assert_eq!(event(&[], running, None), None);
    }

    #[test]
    fn another_modules_hook_or_any_difference_in_a_known_build_is_another_mod() {
        let hooked = [
            Why::SlotHolds(0x7ff8_0000_1000),
            Why::BranchOut {
                site: 0x10,
                target: 0x7ff8_0000_1000,
            },
        ];
        let other = [
            Why::Changed(0x112_8030),
            Why::Candidates(2),
            Why::Unheld(0),
            Why::NoBranch(0x20),
            Why::Unreadable(0x30),
            Why::Misplaced(0x40),
            Why::NoFunctionTable,
            Why::Needs(1),
        ];
        for why in hooked {
            let missing = Missing {
                what: "solveMLCP",
                why,
            };
            assert_eq!(solver_missing(&missing, true), Notice::AnotherMod);
            assert_eq!(solver_missing(&missing, false), Notice::AnotherMod);
        }
        for why in other {
            let missing = Missing {
                what: "solveMLCP",
                why,
            };
            assert_eq!(
                solver_missing(&missing, true),
                Notice::AnotherMod,
                "{why:?}"
            );
            assert_eq!(solver_missing(&missing, false), Notice::NewGame, "{why:?}");
        }
    }

    // No test opens the process-wide outbox (the hooks' tests use their own), so a post here finds it closed and the
    // error names where the notice would have gone.
    #[test]
    fn a_download_goes_with_a_line_for_a_world_and_a_needed_setup_only_to_the_menu() {
        let version = version("0.4.2");
        assert_eq!(
            post(Notice::Downloaded { version }, None),
            Err(
                "notice: update downloaded not shown, neither the main menu nor a world's alert line can show it in \
                 this run"
                    .to_owned()
            )
        );
        assert_eq!(
            post(
                Notice::NeedsSetup {
                    version,
                    running: version
                },
                None
            ),
            Err(
                "notice: update needs a new setup not shown, the main menu cannot show it in this run".to_owned()
            )
        );
        assert!(Notice::Downloaded { version }.alert(None).is_some());
        assert!(Notice::Updated { to: version }.alert(None).is_none());
        // An absurdly long version overflows the English alert line, which is then dropped rather than cut.
        let huge = Version {
            major: u32::MAX,
            minor: u32::MAX,
            patch: u32::MAX,
        };
        assert_eq!(
            Notice::Downloaded { version: huge }.alert(Some("English")),
            None
        );
    }

    #[test]
    fn a_message_is_the_filled_words_with_no_nul_and_none_past_the_popups_limits() {
        let message = Notice::Updated {
            to: version("0.4.1"),
        }
        .message(Some("English"))
        .expect("fits");
        assert_eq!(
            message.to_str().expect("UTF-8"),
            "Retrofit was updated to 0.4.1. If it does not work on this PC, Retrofit goes back to the previous version \
             by itself."
        );
        // Absurdly long versions push the German text over 150 characters.
        let huge = Version {
            major: u32::MAX,
            minor: u32::MAX,
            patch: u32::MAX,
        };
        assert_eq!(
            Notice::GaveWay {
                failed: huge,
                running: huge
            }
            .message(Some("German")),
            None
        );
    }
}
