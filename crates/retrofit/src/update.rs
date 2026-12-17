//! Auto-update. A background thread looks for a newer release, verifies it ([`check`]), writes the new core into its
//! version folder and stages it in slots.txt; the loader runs it from the next start.
//!
//! The default source (`update_source=workshop`) is the Steam Workshop item's folder. It is read once the start is
//! done and again every five minutes after asking Steam to update the item ([`watch`]), and each look also checks
//! that Steam really delivered the item's current version ([`behind`]). The fallback (`update_source=http`) is an
//! HTTP feed, asked two minutes after the start and at most once every six hours. No player data is sent: the feed
//! sees two or three GETs with Retrofit's version in the user agent.
//!
//! Release builds carry no feed URL. The `local-feed` test build asks `http://127.0.0.1:8765/`.

mod behind;
mod check;
mod fetch;
mod folder;
mod install;
pub mod retry;
mod watch;

use std::cell::Cell;
use std::convert;
use std::fs;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use retrofit_update::abi::Started;
use retrofit_update::layout;
use retrofit_update::slots::{self, Slots};
use retrofit_update::test_build::IS_TEST_BUILD;
use retrofit_update::version::Version;
use retrofit_update::workshop::{self, Presence};

use self::behind::Behind;
use self::check::{Answer, Failure, Feed};
use self::fetch::HttpFeed;
use self::folder::FolderFeed;
use self::install::{install, retire};
use crate::config::UpdateSource;
use crate::crash::panic_message;
use crate::hooks::outbox::Shown;
use crate::http::url::Url;
use crate::module::Pinned;
use crate::notice::{self, Notice};
use crate::{config, log, steam};

/// Delay before the feed is first asked, so a download never competes with loading a world. The Workshop item needs
/// no delay: it is already on disk.
const FIRST_WAIT: Duration = Duration::from_secs(120);
const INTERVAL_SECS: u64 = 6 * 60 * 60;
/// Time limit for one whole check, all GETs included.
const CHECK_TIME: Duration = Duration::from_secs(120);

#[cfg(not(feature = "local-feed"))]
const FEED: Option<&str> = None;
#[cfg(feature = "local-feed")]
const FEED: Option<&str> = Some("http://127.0.0.1:8765/");

/// Held from reading slots.txt to writing it: both the update thread and the main menu's button change the file.
static SLOTS: Mutex<()> = Mutex::new(());

/// Where this start's check gets a newer release from.
#[derive(Debug, PartialEq, Eq)]
enum Source {
    /// The Workshop item `item` of the game whose `Release` folder is `release`.
    Item {
        release: PathBuf,
        item: u64,
    },
    Feed(Url),
}

/// How a check treats its source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    /// The Workshop item's folder on local disk: read at every look, nothing recorded.
    Item,
    /// The HTTP feed: asked at most once every six hours, with the time of each check recorded in slots.txt.
    Feed,
}

/// The result of one look: the log line and what the updater does next.
#[derive(Debug, PartialEq, Eq)]
struct Look {
    line: String,
    then: Then,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    /// The item may still change while the game runs, so look again.
    LookAgain,
    /// Nothing can change during this run of the game: stop looking.
    Stop,
    /// This version runs from the next start.
    Staged(Version),
    /// This newer version has to be installed with the setup: stop looking.
    NeedsSetup(Version),
}

/// Starts the update thread if `on` and the build supports the `chosen` source, and logs the reason otherwise.
/// Returns whether the thread runs, so a version it stages can be announced in a world or at the main menu.
///
/// The thread's code stays mapped because this DLL is pinned. Safe to call from DllMain: the thread starts once the
/// loader lock is released.
pub fn spawn(started: &Started, on: bool, chosen: UpdateSource, _pinned: &Pinned) -> bool {
    match wanted(on, IS_TEST_BUILD && workshop::ITEM.is_some()) {
        Ok(None) => {}
        Ok(Some(line)) => log::line(&line),
        Err(line) => {
            log::line(&line);
            return false;
        }
    }
    let source = match source(chosen, workshop::ITEM, FEED, &started.modules_dir) {
        Ok(source) => source,
        Err(line) => {
            log::line(&line);
            return false;
        }
    };
    // The folder the loader actually ran this core from; it can differ from the one slots.txt names.
    let Some(running) = layout::version_of(&started.version_dir) else {
        log::line(&format!(
            "auto-update: off, the core runs from {}, which is not a version folder",
            started.version_dir.display()
        ));
        return false;
    };
    let folder = layout::folder(&started.modules_dir);
    let version_dir = started.version_dir.clone();
    let spawned = thread::Builder::new()
        .name("retrofit update".into())
        .spawn(move || {
            let updated = panic::catch_unwind(AssertUnwindSafe(|| {
                let then = update_from(source, &folder, running);
                if let Some(line) = tell(then, &version_dir, running, notice::post) {
                    log::line(&line);
                }
            }));
            if let Err(payload) = updated {
                log::line(&format!(
                    "auto-update: stopped at a panic: {}",
                    panic_message(&*payload)
                ));
            }
        });
    if let Err(error) = &spawned {
        log::line(&format!("auto-update: off, no thread ({error})"));
    }
    spawned.is_ok()
}

/// The update thread's body: watches the item's folder while the game runs, or asks the feed once. Returns how the
/// last look ended.
fn update_from(source: Source, folder: &Path, running: Version) -> Then {
    match source {
        Source::Item { release, item } => {
            let mut behind = Behind::new(&release, item, folder);
            // Whether Steam accepted the last request to update the item.
            let asked = Cell::new(false);
            watch::watch(
                || {
                    let look = run(folder, running, now(), Origin::Item, || {
                        item_feed(&release, item)
                    });
                    behind.look(now(), asked.get(), log::line, notice::post);
                    look
                },
                || {
                    let requested = steam::request_update(item);
                    asked.set(requested.is_ok());
                    requested
                },
                thread::sleep,
                log::line,
            )
        }
        Source::Feed(feed) => {
            thread::sleep(FIRST_WAIT);
            let look = run(folder, running, now(), Origin::Feed, || {
                HttpFeed::open(feed, Instant::now() + CHECK_TIME)
            });
            log::line(&look.line);
            look.then
        }
    }
}

/// Announces through `post` the newer version the last look ended with, if any. It replaces a pending offer to retry
/// an older version. Returns the log line.
fn tell(
    then: Then,
    version_dir: &Path,
    running: Version,
    post: impl FnOnce(Notice, Option<Shown>) -> Result<String, String>,
) -> Option<String> {
    let line = match then {
        Then::Staged(version) => {
            retry::withdraw();
            post(Notice::Downloaded { version }, None).unwrap_or_else(convert::identity)
        }
        Then::NeedsSetup(version) => {
            retry::withdraw();
            tell_once(version_dir, version, running, post)
        }
        Then::LookAgain | Then::Stop => return None,
    };
    Some(line)
}

/// Posts the notice that `version` needs the setup, at most once per version: once the player has seen it, the
/// version is recorded in the running version's folder. Returns the log line.
fn tell_once(
    version_dir: &Path,
    version: Version,
    running: Version,
    post: impl FnOnce(Notice, Option<Shown>) -> Result<String, String>,
) -> String {
    let told = version_dir.join(layout::TOLD_FILE);
    if told_of(version_dir) == Some(version) {
        return format!("menu notice: {version} needs a new setup, told at an earlier start");
    }
    let remember: Shown = Box::new(move || {
        if let Err(line) = remember_told(&told, version) {
            log::line(&line);
        }
    });
    post(Notice::NeedsSetup { version, running }, Some(remember)).unwrap_or_else(convert::identity)
}

/// The newer version the player was last told needs the setup, as recorded in the running version's folder.
fn told_of(version_dir: &Path) -> Option<Version> {
    let text = fs::read_to_string(version_dir.join(layout::TOLD_FILE)).ok()?;
    text.trim().parse().ok()
}

/// Records `version` in the `told` file. The error is the log line.
fn remember_told(told: &Path, version: Version) -> Result<(), String> {
    fs::write(told, version.to_string()).map_err(|error| {
        format!(
            "menu notice: {} not written ({error}), so the next start tells it again",
            told.display()
        )
    })
}

/// The source `chosen` names, given the Workshop item and feed built into this build and the game's `DLLModules`
/// folder. The error is the log line.
fn source(
    chosen: UpdateSource,
    item: Option<u64>,
    feed: Option<&str>,
    modules_dir: &Path,
) -> Result<Source, String> {
    // A build with an item but no feed uses the item: update_source=http would only turn the updater off.
    let chosen = match (chosen, item, feed) {
        (UpdateSource::Http, Some(_), None) => UpdateSource::Workshop,
        _ => chosen,
    };
    match chosen {
        UpdateSource::Workshop => {
            let item = item.ok_or_else(|| {
                let feed = if feed.is_some() {
                    " (update_source=http asks the feed)"
                } else {
                    ""
                };
                format!("auto-update: no Workshop item in this build{feed}")
            })?;
            let release = modules_dir.parent().ok_or_else(|| {
                format!("auto-update: off, {} has no parent", modules_dir.display())
            })?;
            Ok(Source::Item {
                release: release.to_path_buf(),
                item,
            })
        }
        UpdateSource::Http => {
            let feed = feed.ok_or("auto-update: no feed in this build")?;
            Url::parse(feed)
                .map(Source::Feed)
                .map_err(|error| format!("auto-update: off, {error}"))
        }
    }
}

// The item's folder as a feed, once it holds a manifest signed with this build's key. While Steam is still writing
// the folder, the next look tries again.
fn item_feed(release: &Path, item: u64) -> Result<FolderFeed, String> {
    match workshop::presence(release, item) {
        Presence::Present { folder, .. } => Ok(FolderFeed::new(folder)),
        Presence::Downloading => Err(format!(
            "Steam is still downloading the Workshop item {item}; the next look reads it"
        )),
        Presence::Absent(why) | Presence::Refused(why) => {
            Err(format!("the Workshop item {item}: {why}"))
        }
    }
}

/// One look at the source that `open` opens, at `now` (Unix seconds). The feed is opened only when its check is due.
fn run<F: Feed>(
    folder: &Path,
    running: Version,
    now: u64,
    origin: Origin,
    open: impl FnOnce() -> Result<F, String>,
) -> Look {
    let stop = |line: String| Look {
        line,
        then: Then::Stop,
    };
    // Only the item can change while the game runs (Steam may update it); the feed is asked once.
    let again = |line: String| Look {
        line,
        then: match origin {
            Origin::Item => Then::LookAgain,
            Origin::Feed => Then::Stop,
        },
    };
    let slots = match Slots::load(folder) {
        Ok(slots) => slots,
        Err(error) => {
            return stop(format!(
                "auto-update: off, {} not read ({error})",
                slots::FILE
            ));
        }
    };
    // Another version is set to run from the next start: this run staged it, or the player chose to retry it. Or the
    // loader fell back without rewriting slots.txt (another program held the core, or the write failed), and staging
    // from here would drop the running version and keep the one slots.txt still names.
    if slots.current.version != running {
        return stop(format!(
            "auto-update: not this start, {running} runs but {} names {}",
            slots::FILE,
            slots.current.version
        ));
    }
    if origin == Origin::Feed
        && let Some(at) = slots.checked.filter(|&at| !due(at, now))
    {
        return stop(format!(
            "auto-update: asked {} min ago; asks again after {} hours",
            now.saturating_sub(at) / 60,
            INTERVAL_SECS / 3600
        ));
    }
    let mut feed = match open() {
        Ok(feed) => feed,
        Err(error) => return again(format!("auto-update: off, {error}")),
    };
    // The feed's answer is recorded so it is asked again only after the interval; the item is read at every look.
    let kept = |line: String| match origin {
        Origin::Item => line,
        Origin::Feed => with_record(folder, now, line),
    };
    let answer = match check::check(&mut feed, &slots, retrofit_update::abi::ABI) {
        Ok(answer) => answer,
        Err(Failure::Unreachable(why)) => {
            return again(match origin {
                Origin::Item => format!(
                    "auto-update: the Workshop item is incomplete ({why}); the next look reads it again"
                ),
                Origin::Feed => format!(
                    "auto-update: the feed did not answer ({why}); the next start asks again"
                ),
            });
        }
        Err(Failure::Refused(why)) => return again(kept(format!("auto-update: refused, {why}"))),
    };
    match answer {
        Answer::Newest(version) => again(kept(format!("auto-update: {version} is the newest"))),
        Answer::NotAbove { offered, highest } => again(kept(format!(
            "auto-update: {} offers {offered}, not above {highest}, the highest accepted here",
            origin.name()
        ))),
        Answer::NeedsSetup {
            version,
            loader_abi,
        } => Look {
            line: kept(format!(
                "auto-update: {version} is built for loader ABI {loader_abi}, this loader has {}: the setup \
                 brings that version",
                retrofit_update::abi::ABI
            )),
            then: Then::NeedsSetup(version),
        },
        Answer::Offer { manifest, core } => {
            let version = manifest.version;
            let checked = (origin == Origin::Feed).then_some(now);
            match install(folder, running, &manifest, &core, checked) {
                Ok(dropped) => {
                    let retired = dropped.map_or_else(String::new, |old| retire(folder, &old));
                    Look {
                        line: format!(
                            "auto-update: {version} {} and checked; it runs from the next start{retired}",
                            origin.fetched()
                        ),
                        then: Then::Staged(version),
                    }
                }
                // For the feed this still counts as a check, so a folder that refuses writes does not cost a download
                // at every start. For the item nothing is recorded, and the write is not retried in this run.
                Err(error) => stop(kept(format!(
                    "auto-update: {version} checked but not installed ({error})"
                ))),
            }
        }
    }
}

// Whether the updater runs, given the player's `on`. A test build bound to the Workshop item (`testers`) always
// updates, so no setting can keep a tester on an older version than the item's. `Err` is the log line for an updater
// turned off, `Ok` an optional line to log.
fn wanted(on: bool, testers: bool) -> Result<Option<String>, String> {
    match (on, testers) {
        (true, _) => Ok(None),
        (false, true) => Ok(Some(format!(
            "auto-update: on, a test build bound to a Workshop item always updates (auto_update=0 in {} is not \
             taken)",
            config::FILE_NAME
        ))),
        (false, false) => Err(format!(
            "auto-update: off (auto_update=0 in {})",
            config::FILE_NAME
        )),
    }
}

impl Origin {
    fn name(self) -> &'static str {
        match self {
            Self::Item => "the Workshop item",
            Self::Feed => "the feed",
        }
    }

    // How the new core arrived.
    fn fetched(self) -> &'static str {
        match self {
            Self::Item => "copied from the Workshop item",
            Self::Feed => "downloaded",
        }
    }
}

// Whether a check made at `at` is due again at `now`. A clock set back makes it due.
fn due(at: u64, now: u64) -> bool {
    now < at || now - at >= INTERVAL_SECS
}

// Records `now` in slots.txt as the last check and returns `line`, with the reason appended if the write failed.
fn with_record(folder: &Path, now: u64, line: String) -> String {
    let _writing = writing_slots();
    let recorded = Slots::load(folder).and_then(|slots| {
        Slots {
            checked: Some(now),
            ..slots
        }
        .save(folder)
    });
    match recorded {
        Ok(()) => line,
        Err(error) => format!("{line}; the check's time not kept ({error})"),
    }
}

fn writing_slots() -> MutexGuard<'static, ()> {
    SLOTS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod tests;
