//! Retrying a rolled-back update. When the game never reaches its main menu with a new version, the loader rolls back
//! to the previous one, and the updater never stages that version again by itself. The cause may be gone since (an
//! antivirus, a driver, another mod), so the main menu's RETRY UPDATE button (`hooks::mods_menu`) lets the player run
//! it again.
//!
//! The retry is offered at every start of the version it rolled back to, until the player presses the button or a
//! newer version arrives (which the updater installs itself or, if it needs the setup, announces). A version that
//! faulted in its own code is not offered.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::{convert, fs, io};

use retrofit_update::slots::{Slot, Slots};
use retrofit_update::version::Version;
use retrofit_update::{core_file, layout, trial};

use super::{told_of, writing_slots};
use crate::hooks::outbox::{OUTBOX, Outbox};
use crate::log;
use crate::notice::{self, Notice};

/// The version offered for retry in this run. Nothing panics while the lock is held.
static OFFERED: Mutex<Option<Offer>> = Mutex::new(None);

struct Offer {
    /// Retrofit's folder, which holds slots.txt.
    folder: PathBuf,
    running: Version,
    failed: Version,
}

/// Offers to retry the version that rolled back to the one in `version_dir`, if there is one, and returns it.
pub fn offer(version_dir: &Path) -> Option<Version> {
    let folder = version_dir.parent()?;
    let running = layout::version_of(version_dir)?;
    let failed = to_try_again(folder, running)?;
    // The setup recognizes the folder by its marker. A missing one means the loader could not write it, or an earlier
    // retry was interrupted.
    let marker = folder
        .join(failed.to_string())
        .join(layout::CRASH_MARKER_FILE);
    if !marker.exists() {
        keep(fs::write(marker, trial::reason()));
    }
    *offered() = Some(Offer {
        folder: folder.to_path_buf(),
        running,
        failed,
    });
    log::line(&format!(
        "auto-update: {failed} gave way to {running}, {}; the main menu's button starts it again",
        trial::reason()
    ));
    Some(failed)
}

pub fn is_offered() -> bool {
    offered().is_some()
}

/// Ends the offer for this run: the button goes away, and a popup still waiting no longer mentions it.
pub fn withdraw() {
    let _ = take_back(&OUTBOX);
}

/// The player pressed the button: the offered version runs from the next start, and the game's popup reports that or
/// the failure. Either way the offer ends for this run.
pub fn press() {
    if let Some(offer) = take_back(&OUTBOX) {
        log::line(&carry_out(&offer, |notice| notice::post(notice, None)));
    }
}

// Ends the offer and corrects its popup in `outbox` so it no longer mentions the button.
fn take_back(outbox: &Outbox) -> Option<Offer> {
    let offer = offered().take()?;
    let (failed, running) = (offer.failed, offer.running);
    notice::correct(
        outbox,
        Notice::Stalled { failed, running },
        Notice::GaveWay { failed, running },
    );
    Some(offer)
}

// Restages the offered version and reports the result to the player through `post`; returns the last log line.
fn carry_out(offer: &Offer, post: impl FnOnce(Notice) -> Result<String, String>) -> String {
    let &Offer {
        ref folder,
        running,
        failed: version,
    } = offer;
    let notice = match start_again(folder, running, version) {
        Ok(()) => {
            log::line(&format!(
                "auto-update: {version} runs again from the next start, at the player's word"
            ));
            Notice::Retrying { version, running }
        }
        Err(why) => {
            let line = format!("auto-update: {version} not started again, {why}");
            // Pressed just as the updater staged a newer version, which the updater announces itself.
            if Slots::load(folder).is_ok_and(|slots| slots.highest > version) {
                return line;
            }
            log::line(&line);
            Notice::NotRetried { version }
        }
    };
    post(notice).unwrap_or_else(convert::identity)
}

fn offered() -> MutexGuard<'static, Option<Offer>> {
    OFFERED.lock().unwrap_or_else(PoisonError::into_inner)
}

// The version that rolled back to `running` because it never reached the main menu, provided its core is still there
// and nothing newer is known (neither a version announced as needing the setup nor one named in slots.txt).
fn to_try_again(folder: &Path, running: Version) -> Option<Version> {
    let slots = Slots::load(folder).ok()?;
    let failed = slots.highest;
    if slots.current.version != running || failed <= running {
        return None;
    }
    let dir = folder.join(failed.to_string());
    let newer_told = told_of(&folder.join(running.to_string())).is_some_and(|told| told > failed);
    (!newer_told && trial::gave_up(&dir) && dir.join(layout::CORE_FILE).is_file()).then_some(failed)
}

// Puts `failed` back in slots.txt as a version new here, with `running` to fall back to. Its marker is removed first
// (in a version slots.txt names, a marker reads as a fault) and its start count reset last, so an interruption in
// between leaves it offered again at the next start, or after one more rollback to `running`.
fn start_again(folder: &Path, running: Version, failed: Version) -> Result<(), String> {
    let _writing = writing_slots();
    if to_try_again(folder, running) != Some(failed) {
        return Err("it is not there to try any more".to_owned());
    }
    let dir = folder.join(failed.to_string());
    // slots.txt no longer holds the digest the manifest's signature covered, so the core is hashed as it is now. A core
    // damaged since then passes here: Windows refuses to load it, or its first fault rolls it back again, which costs
    // one start.
    let sha256 = core_file::digest_of(&dir.join(layout::CORE_FILE))
        .map_err(|error| format!("its core could not be read ({error})"))?;
    let slots = Slots::load(folder).map_err(|error| error.to_string())?;
    let again = slots.again(Slot {
        version: failed,
        sha256,
    });
    let marker = dir.join(layout::CRASH_MARKER_FILE);
    let done = gone(&marker)
        .and_then(|()| again.save(folder))
        .and_then(|()| trial::pass(&dir).inspect_err(|_| keep(slots.save(folder))));
    done.map_err(|error| {
        keep(fs::write(&marker, trial::reason()));
        error.to_string()
    })
}

fn gone(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

// Logs a failure to restore the earlier state after a failed write; nothing more can be done.
fn keep(put_back: io::Result<()>) {
    if let Err(error) = put_back {
        log::line(&format!("auto-update: not put back as it was ({error})"));
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use retrofit_testfolder::TestFolder;
    use retrofit_update::slots;

    use super::super::Then;
    use super::*;
    use crate::hooks::outbox::{Message, Screen};

    const CORE: &[u8] = b"the failed core";

    fn version(text: &str) -> Version {
        text.parse().expect("a version")
    }

    fn slot(text: &str) -> Slot {
        Slot {
            version: version(text),
            sha256: "0".repeat(64),
        }
    }

    // 0.7.0 runs after 0.8.0 failed to reach the main menu on every trial start and the loader rolled back.
    fn gave_way(name: &str) -> (TestFolder, PathBuf) {
        let folder = TestFolder::new(name);
        let slots = Slots {
            current: slot("0.7.0"),
            fresh: false,
            previous: None,
            highest: version("0.8.0"),
            checked: Some(5),
        };
        slots.save(&folder).expect("slots written");
        let failed = folder.join("0.8.0");
        for dir in [&folder.join("0.7.0"), &failed] {
            fs::create_dir_all(dir).expect("a version folder");
        }
        fs::write(failed.join(layout::CORE_FILE), CORE).expect("its core");
        for _ in 0..trial::MOST {
            trial::count(&failed).expect("counted");
        }
        fs::write(failed.join(layout::CRASH_MARKER_FILE), trial::reason()).expect("its marker");
        (folder, failed)
    }

    fn offered_in(folder: &Path) -> Option<Version> {
        to_try_again(folder, version("0.7.0"))
    }

    #[test]
    fn a_version_that_never_got_to_the_menu_is_offered_at_every_start_of_the_one_before_it() {
        let (folder, _) = gave_way("retry-offered");
        for _ in 0..2 {
            assert_eq!(offered_in(&folder), Some(version("0.8.0")));
        }
        assert_eq!(to_try_again(&folder, version("0.6.0")), None);
    }

    #[test]
    fn an_offer_puts_a_missing_marker_back_and_ends_once_with_its_popup_corrected() {
        let (folder, failed_dir) = gave_way("retry-offer");
        let marker = failed_dir.join(layout::CRASH_MARKER_FILE);
        fs::remove_file(&marker).expect("removed");
        let running_dir = folder.join("0.7.0");
        assert_eq!(offer(&running_dir), Some(version("0.8.0")));
        assert_eq!(fs::read_to_string(&marker).expect("back"), trial::reason());
        assert!(is_offered());

        let (failed, running) = (version("0.8.0"), version("0.7.0"));
        let words = |notice: Notice| {
            let language = crate::language::saved();
            notice.message(language.as_deref()).expect("words that fit")
        };
        let outbox = Outbox::new();
        let start = Message {
            popup: words(Notice::Stalled { failed, running }),
            question: None,
            alert: None,
            shown: None,
        };
        outbox.open(Screen::Menu, [start]);
        let taken = take_back(&outbox).expect("the offer");
        assert_eq!((taken.failed, taken.running), (failed, running));
        assert!(!is_offered());
        assert!(take_back(&outbox).is_none(), "once");
        assert_eq!(
            outbox.take(Screen::Menu).expect("it waits").popup,
            words(Notice::GaveWay { failed, running })
        );

        // A newer version found by the updater ends the offer, as a press does.
        for then in [
            Then::Staged(version("0.9.0")),
            Then::NeedsSetup(version("0.9.0")),
        ] {
            assert!(offer(&running_dir).is_some());
            let told = super::super::tell(then, &running_dir, running, |notice, _| {
                Ok(notice.name().to_owned())
            });
            assert!(told.is_some_and(|line| line.starts_with("update ")));
            assert!(!is_offered(), "{then:?}");
        }
        assert!(offer(&running_dir).is_some());
        for then in [Then::LookAgain, Then::Stop] {
            let told = super::super::tell(then, &running_dir, running, |_, _| {
                panic!("nothing to tell")
            });
            assert_eq!(told, None);
            assert!(is_offered(), "{then:?}");
        }
        withdraw();
        assert!(!is_offered());
    }

    #[test]
    fn a_press_tells_how_it_went_and_nothing_when_a_newer_version_came_first() {
        let offer = |folder: &Path| Offer {
            folder: folder.to_path_buf(),
            running: version("0.7.0"),
            failed: version("0.8.0"),
        };
        let told = |folder: &Path| {
            let mut told = None;
            let _ = carry_out(&offer(folder), |notice| {
                told = Some(notice);
                Ok(String::new())
            });
            told
        };
        let (folder, failed) = gave_way("retry-press");
        assert_eq!(
            told(&folder),
            Some(Notice::Retrying {
                version: version("0.8.0"),
                running: version("0.7.0"),
            })
        );
        assert_eq!(trial::unfinished(&failed), None);

        let (folder, failed) = gave_way("retry-press-no-core");
        fs::remove_file(failed.join(layout::CORE_FILE)).expect("removed");
        assert_eq!(
            told(&folder),
            Some(Notice::NotRetried {
                version: version("0.8.0"),
            })
        );

        let (folder, _) = gave_way("retry-press-late");
        let staged = Slots::load(&folder)
            .expect("slots read")
            .stage(slot("0.9.0"), true)
            .expect("above the highest");
        staged.save(&folder).expect("slots written");
        assert_eq!(told(&folder), None);
    }

    #[test]
    fn nothing_is_offered_after_a_fault_without_the_core_or_with_nothing_given_up() {
        let (folder, failed) = gave_way("retry-fault");
        fs::write(failed.join(layout::CRASH_MARKER_FILE), "a fault").expect("a marker");
        assert_eq!(offered_in(&folder), None, "a fault in its own code");

        let (folder, failed) = gave_way("retry-no-core");
        fs::remove_file(failed.join(layout::CORE_FILE)).expect("removed");
        assert_eq!(offered_in(&folder), None, "its core is gone");

        let (folder, _) = gave_way("retry-none");
        Slots::installed(slot("0.7.0"))
            .save(&folder)
            .expect("slots written");
        assert_eq!(offered_in(&folder), None, "nothing above the running one");
        let running = folder.join("0.7.0");
        fs::write(running.join(layout::CORE_FILE), CORE).expect("its core");
        for _ in 0..trial::MOST {
            trial::count(&running).expect("counted");
        }
        assert_eq!(offered_in(&folder), None, "the running one itself");
        fs::remove_file(folder.join(slots::FILE)).expect("removed");
        assert_eq!(offered_in(&folder), None, "no slots.txt");
    }

    #[test]
    fn a_newer_version_staged_or_told_to_need_a_setup_ends_the_offer_and_an_older_one_does_not() {
        let (folder, _) = gave_way("retry-told");
        let told = folder.join("0.7.0").join(layout::TOLD_FILE);
        for (other, offered) in [
            ("0.7.5", Some(version("0.8.0"))),
            ("0.8.0", Some(version("0.8.0"))),
            ("0.8.1", None),
        ] {
            fs::write(&told, other).expect("told");
            assert_eq!(offered_in(&folder), offered, "{other}");
        }

        let (folder, _) = gave_way("retry-staged");
        let staged = Slots::load(&folder)
            .expect("slots read")
            .stage(slot("0.9.0"), true)
            .expect("above the highest");
        staged.save(&folder).expect("slots written");
        assert_eq!(offered_in(&folder), None);
        let late = start_again(&folder, version("0.7.0"), version("0.8.0"));
        assert!(late.is_err(), "the button pressed a moment too late");
        assert_eq!(Slots::load(&folder).expect("slots read"), staged);
    }

    #[test]
    fn a_version_started_again_is_as_one_never_started_here_with_the_running_one_before_it() {
        let (folder, failed) = gave_way("retry-again");
        start_again(&folder, version("0.7.0"), version("0.8.0")).expect("started again");
        let slots = Slots::load(&folder).expect("slots read");
        assert_eq!(
            slots,
            Slots {
                current: Slot {
                    version: version("0.8.0"),
                    sha256: retrofit_update::sha256::hex_digest(CORE).expect("hashed"),
                },
                fresh: true,
                previous: Some(slot("0.7.0")),
                highest: version("0.8.0"),
                checked: Some(5),
            }
        );
        assert_eq!(trial::unfinished(&failed), None, "three more starts");
        assert!(!failed.join(layout::CRASH_MARKER_FILE).exists());
        assert_eq!(offered_in(&folder), None);
    }

    #[test]
    fn a_start_again_that_cannot_be_written_leaves_everything_as_it_was() {
        // slots.txt cannot be written: a folder sits where its temp file goes.
        let (folder, failed) = gave_way("retry-slots-held");
        let before = Slots::load(&folder).expect("slots read");
        fs::create_dir(folder.join(slots::TEMP_FILE)).expect("a folder in its place");
        let refused = start_again(&folder, version("0.7.0"), version("0.8.0"));
        assert!(refused.is_err());
        assert_eq!(Slots::load(&folder).expect("slots read"), before);
        assert!(trial::gave_up(&failed));
        assert!(failed.join(layout::CRASH_MARKER_FILE).exists());
        assert_eq!(offered_in(&folder), Some(version("0.8.0")));
    }

    #[test]
    fn a_count_that_cannot_be_deleted_puts_slots_back() {
        use std::os::windows::fs::OpenOptionsExt;

        let (folder, failed) = gave_way("retry-count-held");
        let before = Slots::load(&folder).expect("slots read");
        // Another program holds the count file open without delete sharing.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(failed.join(layout::STARTING_FILE))
            .expect("opened");
        let refused = start_again(&folder, version("0.7.0"), version("0.8.0"));
        drop(held);
        assert!(refused.is_err());
        assert_eq!(Slots::load(&folder).expect("slots read"), before);
        assert_eq!(offered_in(&folder), Some(version("0.8.0")));
    }
}
