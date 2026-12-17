//! The player-facing notices set up at startup: the main menu popup, the alert line inside a world for news that
//! arrives later, and the notice that a fault keeps Retrofit off.

use std::path::Path;

use retrofit_update::layout;
use retrofit_update::start_note::{self, Arrival};
use retrofit_update::version::Version;

use super::discovery::{Game, discover_game, missing_reason};
use crate::hooks::outbox::{Message, OUTBOX, Screen};
use crate::hooks::{alert, popup};
use crate::module::Pinned;
use crate::notice::{self, Notice};
use crate::{crash, language, log};

/// Hooks the game's alert line inside a world, so an update the updater (`updating`) downloads mid-game is announced
/// there. Only while Retrofit runs; when a fault keeps it off, the main menu alone announces it. The same hook sees a
/// world start, which ends this version's trial and tells the speed-up row which world it is, so it goes in for those
/// reasons too. Returns whether it went in.
pub fn in_worlds(pinned: &Pinned, game: &Game, updating: bool) -> bool {
    let installed = game
        .places
        .alert
        .as_ref()
        .map_err(missing_reason)
        .and_then(|sites| {
            // SAFETY: discovery found the sites in the loaded exe.
            unsafe { alert::install(pinned, &game.image, sites, &OUTBOX) }
                .map_err(|error| error.to_string())
        });
    let hooked = installed.is_ok();
    log::line(&match installed {
        Ok(()) if updating => {
            "world notice: an update downloaded later is told in the world's alert line".to_owned()
        }
        Ok(()) => {
            "world notice: hooked only to see worlds start, for this version's trial and the speed-up row (no updater \
             at this start)"
                .to_owned()
        }
        Err(why) if OUTBOX.is_open(Screen::Menu) => {
            format!("world notice: none, {why}; the main menu tells it")
        }
        Err(why) => format!("world notice: none, {why}"),
    });
    hooked
}

/// The notice the main menu shows while Retrofit runs. A problem the player can act on outranks the event in the
/// loader's `notes`; `offered` is the version the menu's button offers to start again.
pub fn running_notice(
    problem: Option<Notice>,
    notes: &[String],
    offered: Option<Version>,
) -> Option<Notice> {
    problem.or_else(|| running_version().and_then(|running| notice::event(notes, running, offered)))
}

fn running_version() -> Option<Version> {
    env!("CARGO_PKG_VERSION").parse().ok()
}

/// Hooks the game's own popup at the main menu, in the game's language, with its breadcrumb in this version's folder.
/// A second after the menu opens it shows the notice the last start left unanswered, then `start`. With `later` (the
/// updater or the Steam check may still post one) it stays in for notices that arrive afterwards.
pub fn at_menu(
    pinned: &Pinned,
    game: &Game,
    start: Option<Notice>,
    version_dir: &Path,
    later: bool,
) {
    let breadcrumb = version_dir.join(layout::NOTICE_FILE);
    let unanswered = unanswered_notice(&breadcrumb);
    // Text that does not fit drops only that notice; the menu still shows anything posted later.
    let message = start.and_then(|notice| {
        let message = notice.message(language::saved().as_deref());
        if message.is_none() {
            log::line(&format!(
                "menu notice: {} not shown, its words do not fit the game's popup",
                notice.name()
            ));
        }
        message
    });
    let start = start.filter(|_| message.is_some());
    if start.is_none() && unanswered.is_none() && !later {
        return;
    }
    let again = unanswered.is_some();
    let message = message.map(|popup| Message {
        popup,
        question: None,
        alert: None,
        shown: None,
    });
    let first = unanswered.into_iter().chain(message).collect();
    let installed = game
        .places
        .popup
        .as_ref()
        .map_err(missing_reason)
        .and_then(|sites| {
            // SAFETY: discovery found the sites in the loaded exe.
            unsafe { popup::install(pinned, &game.image, sites, &OUTBOX, first, breadcrumb) }
                .map_err(|error| error.to_string())
        });
    if again {
        log::line(&match &installed {
            Ok(()) => {
                "menu notice: the one the last start left unanswered, asked again first".to_owned()
            }
            Err(why) => format!(
                "menu notice: the one the last start left unanswered not asked again, {why}"
            ),
        });
    }
    let what = start.map_or("a notice posted later", Notice::name);
    log::line(&match (installed, start) {
        (Ok(()), Some(notice)) => format!(
            "menu notice: {}, shown once at the main menu a second after it opens",
            notice.name()
        ),
        (Ok(()), None) => {
            "menu notice: none at the start; a notice posted later (an update, Steam's answer) is told at the main menu"
                .to_owned()
        }
        (Err(why), _) => format!("menu notice: {what} not shown, {why}"),
    });
}

/// Deletes the notice left without its OK in `version_dir` when the loader's `notes` say this start fell back from
/// another version. What it announced for the next start (an update downloaded, or a retry) has already happened.
pub fn forget_outdated(notes: &[String], version_dir: &Path) {
    if !matches!(
        start_note::arrival_in(notes),
        Some(Arrival::BackFrom { .. })
    ) {
        return;
    }
    match std::fs::remove_file(version_dir.join(layout::NOTICE_FILE)) {
        Ok(()) => log::line(
            "menu notice: the one left unanswered not asked again, another version was to run since",
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => log::line(&format!(
            "menu notice: the one left unanswered could not be deleted ({error})"
        )),
    }
}

// The notice whose breadcrumb is still on disk. It never got its answer, because the game crashed or closed while it
// was up or being requested, so it is shown again, with its question. Text that cannot be read or would not fit the
// popup is logged and dropped; the next popup's breadcrumb replaces it.
fn unanswered_notice(breadcrumb: &Path) -> Option<Message> {
    let unanswered = popup::unanswered(breadcrumb)
        .map_err(|why| log::line(&format!("menu notice: none shown again, {why}")))
        .ok()??;
    let Some(popup) = notice::popup_words(unanswered.words) else {
        log::line(&format!(
            "menu notice: none shown again, the words in {} do not fit the game's popup",
            breadcrumb.display()
        ));
        return None;
    };
    Some(Message {
        popup,
        question: unanswered.question.and_then(notice::popup_words),
        alert: None,
        shown: None,
    })
}

/// Shows, once per crash marker, that the marker keeps Retrofit off, along with the version the updater stages while
/// it runs (`updating`). After that one notice discovery is not run at all, so a fault in it cannot repeat every start.
pub fn fault_once(pinned: &Pinned, version_dir: &Path, updating: bool) {
    match fault_to_tell(version_dir) {
        Ok(version) => {
            if let Some(game) = discover_game() {
                at_menu(
                    pinned,
                    &game,
                    Some(Notice::FaultOff { version }),
                    version_dir,
                    updating,
                );
            }
        }
        Err(why) => log::line(&format!("menu notice: off after a fault not shown, {why}")),
    }
}

// The version whose marker the main menu should announce, noting the marker first. It is noted before discovery runs:
// with a marker present the fault watch stays off, so a fault in discovery or the popup costs one more crash, never a
// loop.
fn fault_to_tell(version_dir: &Path) -> Result<Version, String> {
    if crash::noticed(version_dir) {
        return Err("it was tried for this marker already".to_owned());
    }
    let version = layout::version_of(version_dir)
        .ok_or_else(|| "the version folder's name is not a version".to_owned())?;
    crash::note_noticed(version_dir)
        .map_err(|error| format!("the marker could not be noted ({error})"))?;
    Ok(version)
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;
    use retrofit_update::slots::GaveWay;

    use super::*;

    #[test]
    fn a_problem_outranks_the_loaders_event_which_names_this_cores_version() {
        let running = running_version().expect("the crate's version is of the form 1.2.3");
        assert_eq!(running.to_string(), env!("CARGO_PKG_VERSION"));
        let new_here = vec![retrofit_update::start_note::line(
            "0.4.0",
            running,
            retrofit_update::start_note::Arrival::New,
        )];
        assert_eq!(
            running_notice(None, &new_here, None),
            Some(Notice::Updated { to: running })
        );
        assert_eq!(
            running_notice(Some(Notice::AnotherMod), &new_here, None),
            Some(Notice::AnotherMod)
        );
        assert_eq!(
            running_notice(Some(Notice::NewGame), &[], None),
            Some(Notice::NewGame)
        );
        assert_eq!(running_notice(None, &[], None), None);
        let failed = "99.0.0".parse().expect("a version");
        let back = [start_note::line(
            "0.4.0",
            running,
            Arrival::BackFrom {
                failed,
                why: GaveWay::Stalled,
            },
        )];
        assert_eq!(
            running_notice(None, &back, Some(failed)),
            Some(Notice::Stalled { failed, running })
        );
    }

    #[test]
    fn a_notice_left_without_ok_is_outdated_once_another_version_was_to_run_since() {
        let version_dir = TestFolder::new("outdated-notice");
        let path = version_dir.join(layout::NOTICE_FILE);
        let running = running_version().expect("a version");
        let note = |arrival| [start_note::line("0.4.0", running, arrival)];
        std::fs::write(&path, popup::breadcrumb_of(c"words", None)).expect("written");
        for kept in [Arrival::Running, Arrival::New] {
            forget_outdated(&note(kept), &version_dir);
            assert!(path.exists());
        }
        let back = note(Arrival::BackFrom {
            failed: "99.0.0".parse().expect("a version"),
            why: GaveWay::Crashed,
        });
        forget_outdated(&back, &version_dir);
        assert!(!path.exists());
        let ((), lines) = log::capture::lines(|| forget_outdated(&back, &version_dir));
        assert!(lines.is_empty(), "none there: {lines:?}");
    }

    #[test]
    fn a_marker_is_told_once_and_only_in_a_version_folder() {
        let root = TestFolder::new("fault-tell");
        let version_dir = root.join("0.4.2");
        std::fs::create_dir_all(&version_dir).expect("a temp dir");
        let none = fault_to_tell(&version_dir);
        assert!(
            none.as_ref()
                .is_err_and(|why| why.starts_with("the marker could not be noted (")),
            "no marker, nothing to note: {none:?}"
        );
        assert!(!version_dir.join(crash::MARKER_FILE_NAME).exists());
        crash::MarkerPath::in_dir(&version_dir)
            .write(b"fault 0xc0000005 at retrofit_core.dll+0x10")
            .expect("written");
        // An unanswered notice does not block this one; both are shown.
        std::fs::write(version_dir.join(layout::NOTICE_FILE), "left").expect("written");
        assert_eq!(
            fault_to_tell(&version_dir),
            Ok(Version {
                major: 0,
                minor: 4,
                patch: 2
            })
        );
        assert!(crash::noticed(&version_dir), "noted before it is shown");
        assert_eq!(
            fault_to_tell(&version_dir),
            Err("it was tried for this marker already".to_owned())
        );
        let other_dir = root.join("other");
        std::fs::create_dir_all(&other_dir).expect("a temp dir");
        crash::MarkerPath::in_dir(&other_dir)
            .write(b"fault")
            .expect("written");
        assert_eq!(
            fault_to_tell(&other_dir),
            Err("the version folder's name is not a version".to_owned())
        );
        assert!(!crash::noticed(&other_dir), "not noted when not told");
    }

    #[test]
    fn a_notice_left_without_an_answer_is_asked_again_and_one_that_cannot_be_shown_is_dropped() {
        let version_dir = TestFolder::new("breadcrumb");
        let path = version_dir.join(layout::NOTICE_FILE);
        let found = |bytes: &[u8]| {
            std::fs::write(&path, bytes).expect("written");
            unanswered_notice(&path).map(|message| (message.popup, message.question))
        };
        let words = c"Retrofit 0.5.2 did not work on this PC, so Retrofit went back to 0.5.1.";
        let question = c"Retrofit 0.9.0 needs a new setup. Open Retrofit's page?";
        let long = std::ffi::CString::new("x".repeat(151)).expect("no NUL");
        let again = found(&popup::breadcrumb_of(words, None));
        let asked = found(&popup::breadcrumb_of(words, Some(question)));
        let long_question = found(&popup::breadcrumb_of(words, Some(&long)));
        let too_long = found(&popup::breadcrumb_of(&long, None));
        let empty = found(&popup::breadcrumb_of(c"", Some(question)));
        // A breadcrumb as versions before 0.5.4 wrote it, with no words.
        let old =
            found(b"Retrofit asked the game for a main menu notice and waits for its OK.\r\n");
        std::fs::remove_file(&path).expect("deleted");
        let none = unanswered_notice(&path);
        assert_eq!(again, Some((words.to_owned(), None)));
        assert_eq!(
            asked,
            Some((words.to_owned(), Some(question.to_owned()))),
            "asked again with its question"
        );
        assert_eq!(
            long_question,
            Some((words.to_owned(), None)),
            "a question that does not fit leaves the words, with OK"
        );
        assert_eq!(too_long, None);
        assert_eq!(empty, None);
        assert_eq!(old, None);
        assert!(none.is_none());
    }
}
