//! `DLLModules\Retrofit\slots.txt`: which core version runs, the version it falls back to, and the highest version
//! ever accepted in this install.
//!
//! ```text
//! # Written by Retrofit: which version runs. Do not edit.
//! format 1
//! current 0.4.1 <sha256>
//! tries 3
//! previous 0.4.0 <sha256>
//! highest 0.4.1
//! checked 1763661600
//! ```
//!
//! Like an A/B system update, a newly installed version keeps the previous one to fall back to. The loader goes back to
//! it when the current version left a crash marker in its folder (a fault in its own code), when its core no longer
//! matches its digest, or when a new version never got the game to its main menu ([`crate::trial`]); in a release
//! build, also when Windows will not load an intact core. Nothing at or below `highest` is staged again, so a
//! rolled-back version is never applied a second time on its own and a feed cannot hand back an older one. Only the
//! player can have a version tried again, and only one rolled back for never reaching the main menu
//! ([`Slots::again`]).
//!
//! `tries` marks a version that has not started yet and is dropped at its first start. Its number means nothing; it is
//! the value every loader in the field accepts there.
//!
//! The setup writes the first file. The loader rewrites it once a new version has loaded or when it rolls one back, the
//! updater when it stages a version or records a check, and the main menu's button when the player has a version tried
//! again. Each write replaces the whole file through a flushed temp file, so a power cut leaves either the old file or
//! the new one.

use std::fmt;
use std::io;
use std::path::Path;

use crate::core_file::CoreFile;
use crate::version::Version;
use crate::{disk, sha256};

pub const FILE: &str = "slots.txt";
/// The temporary file slots.txt is written to before it is renamed into place.
pub const TEMP_FILE: &str = "slots.txt.new";
const HEADER: &str = "# Written by Retrofit: which version runs. Do not edit.";
const FORMAT: &str = "1";
/// Read limit; a longer file was not written by Retrofit.
pub const MOST_BYTES: u64 = 4096;
/// The `tries` value written for a version that has not started yet, and the highest value loaders in the field
/// accept.
const TRIES: u8 = 3;

/// A version of the core and the SHA-256 of its `retrofit_core.dll`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub version: Version,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slots {
    pub current: Slot,
    /// `current` has not started in this install yet (the `tries` line).
    pub fresh: bool,
    /// The version `current` falls back to.
    pub previous: Option<Slot>,
    pub highest: Version,
    /// When the updater last checked its feed, in Unix seconds.
    pub checked: Option<u64>,
}

/// What the loader found in a version's folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub core: CoreFile,
    /// A crash marker is present: a fault in this version's own code.
    pub crashed: bool,
    /// On trial, and none of its last [`crate::trial::MOST`] starts reached the main menu.
    pub stalled: bool,
}

/// Why the current version was rolled back to the previous one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GaveWay {
    Crashed,
    Damaged,
    /// New in this install, and start after start the game never reached its main menu with it.
    Stalled,
    /// Its core could not be read, or was locked or short of memory while Windows loaded it. Applies to this start
    /// only.
    Unread,
    /// Its core is intact but Windows would not load it. Release builds only.
    Refused,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    /// Load `slot`, after writing `write` if present. `gave_way` names the version rolled back in its favour, and why.
    Run {
        slot: Slot,
        write: Option<Slots>,
        gave_way: Option<(Version, GaveWay)>,
    },
    /// Nothing to load: the current core is damaged or unreadable and no intact previous version is left.
    Off,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotsError(String);

impl fmt::Display for SlotsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SlotsError {}

impl Slots {
    /// What the setup writes: `slot` runs, with no previous version.
    pub fn installed(slot: Slot) -> Self {
        Self {
            highest: slot.version,
            current: slot,
            fresh: false,
            previous: None,
            checked: None,
        }
    }

    /// Decides what the loader does at a start. `found` inspects a version's folder; it is called for the previous
    /// version only when the current one cannot run.
    pub fn start(&self, mut found: impl FnMut(&Slot) -> Found) -> Start {
        let now = found(&self.current);
        let failure = match now.core {
            CoreFile::Damaged => Some(GaveWay::Damaged),
            CoreFile::Unread => Some(GaveWay::Unread),
            CoreFile::Intact if now.crashed => Some(GaveWay::Crashed),
            CoreFile::Intact => now.stalled.then_some(GaveWay::Stalled),
        };
        let Some(why) = failure else {
            return Start::Run {
                slot: self.current.clone(),
                write: self.fresh.then(|| Self {
                    fresh: false,
                    ..self.clone()
                }),
                gave_way: None,
            };
        };
        match self.give_way(why, &mut found) {
            Some(back) => Start::Run {
                slot: back.current.clone(),
                write: (why != GaveWay::Unread).then_some(back),
                gave_way: Some((self.current.version, why)),
            },
            // No version to fall back to: the core runs and its own crash-marker check decides.
            None if now.core == CoreFile::Intact => Start::Run {
                slot: self.current.clone(),
                write: None,
                gave_way: None,
            },
            None => Start::Off,
        }
    }

    /// Slots with the previous version made current for good because the current one failed as `why` says, or `None`
    /// when there is no usable previous version. A previous version with a crash marker stays switched off by it and
    /// only checks for updates, so it is a fallback when the current core cannot run at all, but not in place of a
    /// current version that crashed. When a `Refused` version falls back to such a version, it is kept as the previous
    /// one so the next start tries it again: it is intact and the only one that could run here.
    pub fn give_way(&self, why: GaveWay, mut found: impl FnMut(&Slot) -> Found) -> Option<Self> {
        let previous = self.previous.as_ref()?;
        let then = found(previous);
        let serves = !then.crashed || why != GaveWay::Crashed;
        let again = why == GaveWay::Refused && then.crashed;
        (then.core == CoreFile::Intact && serves).then(|| Self {
            current: previous.clone(),
            fresh: false,
            previous: again.then(|| self.current.clone()),
            highest: self.highest,
            checked: self.checked,
        })
    }

    /// Slots that run `new` from the next start, or `None` when `new` is not above the highest version ever accepted
    /// here. Its fallback is the running version if that one `has_run` here, otherwise the running version's fallback.
    pub fn stage(&self, new: Slot, has_run: bool) -> Option<Self> {
        (new.version > self.highest).then(|| Self {
            highest: new.version,
            previous: if has_run {
                Some(self.current.clone())
            } else {
                self.previous.clone()
            },
            current: new,
            fresh: true,
            checked: self.checked,
        })
    }

    /// Slots that run `failed`, a version rolled back in favour of the running one, from the next start as a new
    /// version, with the running version as its fallback.
    pub fn again(&self, failed: Slot) -> Self {
        Self {
            previous: Some(self.current.clone()),
            current: failed,
            fresh: true,
            highest: self.highest,
            checked: self.checked,
        }
    }

    pub fn to_text(&self) -> String {
        let mut text = format!(
            "{HEADER}\r\nformat {FORMAT}\r\ncurrent {} {}\r\n",
            self.current.version, self.current.sha256
        );
        if self.fresh {
            text += &format!("tries {TRIES}\r\n");
        }
        if let Some(previous) = &self.previous {
            text += &format!("previous {} {}\r\n", previous.version, previous.sha256);
        }
        text += &format!("highest {}\r\n", self.highest);
        if let Some(checked) = self.checked {
            text += &format!("checked {checked}\r\n");
        }
        text
    }

    pub fn parse(text: &str) -> Result<Self, SlotsError> {
        let mut format = false;
        let mut current = None;
        let mut tries = None;
        let mut previous = None;
        let mut highest = None;
        let mut checked = None;
        for (index, line) in text.lines().enumerate() {
            let number = index + 1;
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut words = line.split(' ');
            let key = words.next().unwrap_or_default();
            let values: Vec<&str> = words.collect();
            if !format {
                if key != "format" || values != [FORMAT] {
                    return Err(bad(
                        number,
                        format!("the first line is not 'format {FORMAT}'"),
                    ));
                }
                format = true;
                continue;
            }
            match key {
                "current" => set(&mut current, slot(number, &values)?, number, key)?,
                "previous" => set(&mut previous, slot(number, &values)?, number, key)?,
                "tries" => {
                    let left = one(number, &values)?
                        .parse::<u8>()
                        .ok()
                        .filter(|&left| left <= TRIES)
                        .ok_or_else(|| bad(number, format!("tries is not 0 to {TRIES}")))?;
                    set(&mut tries, left, number, key)?;
                }
                "highest" => {
                    let version = one(number, &values)?
                        .parse()
                        .map_err(|error| bad(number, error))?;
                    set(&mut highest, version, number, key)?;
                }
                "checked" => {
                    let at = one(number, &values)?
                        .parse()
                        .map_err(|_| bad(number, "checked is not a count of seconds"))?;
                    set(&mut checked, at, number, key)?;
                }
                _ => return Err(bad(number, format!("unknown key '{key}'"))),
            }
        }
        let current: Slot = current.ok_or_else(|| missing("current"))?;
        let highest = highest.ok_or_else(|| missing("highest"))?;
        if previous
            .as_ref()
            .is_some_and(|previous: &Slot| previous.version == current.version)
        {
            return Err(SlotsError(format!(
                "{FILE}: previous is the current version"
            )));
        }
        let top = previous.as_ref().map_or(current.version, |previous| {
            previous.version.max(current.version)
        });
        if highest < top {
            return Err(SlotsError(format!(
                "{FILE}: highest {highest} is below a version it names"
            )));
        }
        Ok(Self {
            current,
            fresh: tries.is_some(),
            previous,
            highest,
            checked,
        })
    }

    /// Reads slots.txt from `folder`.
    pub fn load(folder: &Path) -> io::Result<Self> {
        let invalid = |why: String| io::Error::new(io::ErrorKind::InvalidData, why);
        let bytes = disk::read_at_most(&folder.join(FILE), MOST_BYTES)?;
        if bytes.len() as u64 > MOST_BYTES {
            return Err(invalid(format!("{FILE} is longer than {MOST_BYTES} bytes")));
        }
        let text = String::from_utf8(bytes).map_err(|_| invalid(format!("{FILE} is not UTF-8")))?;
        Self::parse(&text).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }

    /// Replaces slots.txt in `folder` through a flushed temp file, so a power cut leaves either the old file or this
    /// one.
    pub fn save(&self, folder: &Path) -> io::Result<()> {
        let text = self.to_text();
        disk::replace(&folder.join(FILE), &folder.join(TEMP_FILE), text.as_bytes())
    }
}

fn bad(line: usize, what: impl fmt::Display) -> SlotsError {
    SlotsError(format!("{FILE} line {line}: {what}"))
}

fn missing(key: &str) -> SlotsError {
    SlotsError(format!("{FILE}: no '{key}' line"))
}

fn set<T>(field: &mut Option<T>, value: T, line: usize, key: &str) -> Result<(), SlotsError> {
    if field.replace(value).is_some() {
        return Err(bad(line, format!("a second '{key}' line")));
    }
    Ok(())
}

fn one<'a>(line: usize, values: &[&'a str]) -> Result<&'a str, SlotsError> {
    match values {
        [value] => Ok(value),
        _ => Err(bad(line, "not one value")),
    }
}

fn slot(line: usize, values: &[&str]) -> Result<Slot, SlotsError> {
    let [version, digest] = values else {
        return Err(bad(line, "not a version and a SHA-256"));
    };
    let version = version.parse().map_err(|error| bad(line, error))?;
    if !sha256::is_hex_digest(digest) {
        return Err(bad(line, "not a SHA-256 in lowercase hex"));
    }
    Ok(Slot {
        version,
        sha256: (*digest).to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use retrofit_testfolder::TestFolder;

    use super::*;

    fn slot_of(version: &str) -> Slot {
        Slot {
            version: version.parse().expect("a version"),
            sha256: sha256::hex_digest(version.as_bytes()).expect("hashed"),
        }
    }

    fn version(text: &str) -> Version {
        text.parse().expect("a version")
    }

    // 0.4.1 staged over 0.4.0 and not started yet.
    fn staged() -> Slots {
        Slots::installed(slot_of("0.4.0"))
            .stage(slot_of("0.4.1"), true)
            .expect("staged")
    }

    // 0.4.1 after its first start, with 0.4.0 as its fallback.
    fn started() -> Slots {
        Slots {
            fresh: false,
            ..staged()
        }
    }

    // A `Found` in which 0.4.1 faulted in its own code.
    fn crashed_041(slot: &Slot) -> Found {
        Found {
            crashed: slot.version == version("0.4.1"),
            ..WELL
        }
    }

    const WELL: Found = Found {
        core: CoreFile::Intact,
        crashed: false,
        stalled: false,
    };

    #[test]
    fn slots_read_back_as_written() {
        let full = Slots {
            checked: Some(1_763_661_600),
            ..staged()
        };
        for slots in [Slots::installed(slot_of("0.4.0")), started(), full] {
            assert_eq!(Slots::parse(&slots.to_text()), Ok(slots.clone()));
        }
    }

    #[test]
    fn a_fresh_version_is_written_with_the_tries_every_loader_accepts() {
        assert!(staged().to_text().contains("\r\ntries 3\r\n"));
        assert!(!started().to_text().contains("tries"));
        let digest = sha256::hex_digest(b"x").expect("hashed");
        for left in 0..=TRIES {
            let text = format!("format 1\ncurrent 0.4.1 {digest}\ntries {left}\nhighest 0.4.1\n");
            assert!(Slots::parse(&text).expect("parsed").fresh, "{text}");
        }
    }

    #[test]
    fn a_file_retrofit_did_not_write_is_refused_with_its_line() {
        let digest = sha256::hex_digest(b"x").expect("hashed");
        let good = format!("format 1\ncurrent 0.4.1 {digest}\nhighest 0.4.1\n");
        assert!(Slots::parse(&good).is_ok());
        let cases = [
            (
                format!("current 0.4.1 {digest}\nhighest 0.4.1\n"),
                "line 1: the first line",
            ),
            (
                format!("format 2\ncurrent 0.4.1 {digest}\nhighest 0.4.1\n"),
                "line 1: the first line",
            ),
            (format!("{good}turbo 1\n"), "line 4: unknown key 'turbo'"),
            (
                format!("{good}highest 0.4.2\n"),
                "line 4: a second 'highest' line",
            ),
            (
                format!("format 1\ncurrent 0.4 {digest}\nhighest 0.4.1\n"),
                "line 2: not a version",
            ),
            (
                format!(
                    "format 1\ncurrent 0.4.1 {}\nhighest 0.4.1\n",
                    digest.to_uppercase()
                ),
                "line 2: not a SHA-256",
            ),
            (
                format!("format 1\ncurrent 0.4.1 {digest} x\nhighest 0.4.1\n"),
                "line 2: not a version and a SHA-256",
            ),
            (format!("{good}tries 4\n"), "line 4: tries is not 0 to 3"),
            (format!("{good}tries -1\n"), "line 4: tries is not 0 to 3"),
            (
                format!("{good}checked yesterday\n"),
                "line 4: checked is not",
            ),
            (format!("{good}checked 1 2\n"), "line 4: not one value"),
            ("format 1\nhighest 0.4.1\n".to_owned(), "no 'current' line"),
            (
                format!("format 1\ncurrent 0.4.1 {digest}\n"),
                "no 'highest' line",
            ),
            (
                format!("format 1\ncurrent 0.4.1 {digest}\nhighest 0.4.0\n"),
                "highest 0.4.0 is below",
            ),
            (
                format!("{good}previous 0.5.0 {digest}\n"),
                "highest 0.4.1 is below",
            ),
            (
                format!("{good}previous 0.4.1 {digest}\n"),
                "previous is the current version",
            ),
        ];
        for (text, expected) in cases {
            let error = Slots::parse(&text).expect_err(&text).to_string();
            assert!(error.contains(expected), "{error:?} for {text:?}");
        }
    }

    #[test]
    fn a_started_version_runs_and_nothing_is_written() {
        for slots in [Slots::installed(slot_of("0.4.0")), started()] {
            assert_eq!(
                slots.start(|_| WELL),
                Start::Run {
                    slot: slots.current.clone(),
                    write: None,
                    gave_way: None
                }
            );
        }
    }

    #[test]
    fn a_fresh_version_runs_and_its_first_start_is_written() {
        assert_eq!(
            staged().start(|_| WELL),
            Start::Run {
                slot: slot_of("0.4.1"),
                write: Some(started()),
                gave_way: None
            }
        );
    }

    // Before 0.5.3 a version was dropped after three sessions that did not end cleanly, and under SM RTX none does.
    #[test]
    fn a_new_version_keeps_running_however_its_sessions_ended() {
        let mut slots = staged();
        for start in 1..=10 {
            let Start::Run {
                slot,
                write,
                gave_way: None,
            } = slots.start(|_| WELL)
            else {
                panic!("0.4.1 gave way at start {start}");
            };
            assert_eq!(slot, slot_of("0.4.1"));
            slots = write.unwrap_or(slots);
        }
        assert_eq!(slots, started());
    }

    #[test]
    fn a_crash_marker_gives_way_at_once_fresh_or_started() {
        for slots in [staged(), started()] {
            assert_eq!(
                slots.start(crashed_041),
                Start::Run {
                    slot: slot_of("0.4.0"),
                    write: Some(Slots::installed(slot_of("0.4.0")).with_highest("0.4.1")),
                    gave_way: Some((version("0.4.1"), GaveWay::Crashed)),
                }
            );
        }
    }

    #[test]
    fn a_version_that_never_got_to_the_menu_gives_way_even_to_one_that_faulted() {
        for crashed in [false, true] {
            let start = started().start(|slot| {
                let current = slot.version == version("0.4.1");
                Found {
                    stalled: current,
                    crashed: crashed && !current,
                    ..WELL
                }
            });
            assert_eq!(
                start,
                Start::Run {
                    slot: slot_of("0.4.0"),
                    write: Some(Slots::installed(slot_of("0.4.0")).with_highest("0.4.1")),
                    gave_way: Some((version("0.4.1"), GaveWay::Stalled)),
                }
            );
        }
    }

    #[test]
    fn a_damaged_core_gives_way_and_with_nothing_intact_left_nothing_loads() {
        let damaged = Found {
            core: CoreFile::Damaged,
            ..WELL
        };
        let start = started().start(|slot| {
            if slot.version == version("0.4.1") {
                damaged
            } else {
                WELL
            }
        });
        assert!(matches!(
            start,
            Start::Run { ref slot, gave_way: Some((_, GaveWay::Damaged)), .. } if *slot == slot_of("0.4.0")
        ));
        assert_eq!(started().start(|_| damaged), Start::Off);
        assert_eq!(
            Slots::installed(slot_of("0.4.0")).start(|_| damaged),
            Start::Off
        );
    }

    #[test]
    fn a_core_that_cannot_run_gives_way_even_to_one_that_faulted() {
        for (core, why, kept) in [
            (CoreFile::Damaged, GaveWay::Damaged, true),
            (CoreFile::Unread, GaveWay::Unread, false),
        ] {
            let start = started().start(|slot| {
                let current = slot.version == version("0.4.1");
                Found {
                    core: if current { core } else { CoreFile::Intact },
                    crashed: !current,
                    ..WELL
                }
            });
            assert_eq!(
                start,
                Start::Run {
                    slot: slot_of("0.4.0"),
                    write: kept.then(|| Slots::installed(slot_of("0.4.0")).with_highest("0.4.1")),
                    gave_way: Some((version("0.4.1"), why)),
                }
            );
        }
    }

    #[test]
    fn a_refused_version_stays_behind_one_that_faulted_and_goes_behind_one_that_runs() {
        for crashed in [true, false] {
            let back = started()
                .give_way(GaveWay::Refused, |_| Found { crashed, ..WELL })
                .expect("an intact version before it");
            assert_eq!(back.current, slot_of("0.4.0"));
            assert_eq!(back.previous, crashed.then(|| slot_of("0.4.1")));
            assert_eq!(Slots::parse(&back.to_text()), Ok(back));
        }
    }

    #[test]
    fn an_unread_core_gives_way_for_that_start_alone() {
        let unread = Found {
            core: CoreFile::Unread,
            ..WELL
        };
        let only_current = |slot: &Slot| {
            if slot.version == version("0.4.1") {
                unread
            } else {
                WELL
            }
        };
        assert_eq!(
            started().start(only_current),
            Start::Run {
                slot: slot_of("0.4.0"),
                write: None,
                gave_way: Some((version("0.4.1"), GaveWay::Unread)),
            }
        );
        assert_eq!(started().start(|_| unread), Start::Off);
    }

    #[test]
    fn with_nothing_to_give_way_to_the_current_core_runs_and_decides_itself() {
        let crashed = Found {
            crashed: true,
            ..WELL
        };
        let stays = |slots: &Slots| Start::Run {
            slot: slots.current.clone(),
            write: None,
            gave_way: None,
        };
        for slots in [Slots::installed(slot_of("0.4.0")), started()] {
            assert_eq!(slots.start(|_| crashed), stays(&slots));
        }
        let alone = Slots::installed(slot_of("0.4.1"));
        let stalled = Found {
            stalled: true,
            ..WELL
        };
        assert_eq!(alone.start(|_| stalled), stays(&alone));
    }

    #[test]
    fn the_previous_folder_is_looked_into_only_when_the_current_cannot_run() {
        let mut asked = Vec::new();
        started().start(|slot| {
            asked.push(slot.version);
            WELL
        });
        assert_eq!(asked, [version("0.4.1")]);
        asked.clear();
        started().start(|slot| {
            asked.push(slot.version);
            crashed_041(slot)
        });
        assert_eq!(asked, [version("0.4.1"), version("0.4.0")]);
    }

    #[test]
    fn a_version_is_staged_only_above_the_highest() {
        let installed = Slots::installed(slot_of("0.4.0"));
        let staged = installed.stage(slot_of("0.4.1"), true).expect("staged");
        assert!(staged.fresh);
        assert_eq!(staged.previous, Some(slot_of("0.4.0")));
        assert_eq!(staged.highest, version("0.4.1"));
        assert_eq!(installed.stage(slot_of("0.4.0"), true), None);
        assert_eq!(installed.stage(slot_of("0.3.9"), true), None);
        let previous = |has_run| {
            let next = staged.stage(slot_of("0.4.2"), has_run).expect("staged");
            next.previous.map(|slot| slot.version)
        };
        assert_eq!(previous(true), Some(version("0.4.1")));
        assert_eq!(
            previous(false),
            Some(version("0.4.0")),
            "0.4.1 has shown nothing"
        );
        // Once 0.4.1 has been rolled back it is never staged again; a later version still is.
        let Start::Run {
            write: Some(after), ..
        } = started().start(crashed_041)
        else {
            panic!("0.4.1 did not give way");
        };
        assert_eq!(after.stage(slot_of("0.4.1"), true), None);
        assert!(after.stage(slot_of("0.4.2"), true).is_some());
    }

    #[test]
    fn a_version_that_gave_way_runs_again_as_new_with_the_running_one_to_give_way_to() {
        let after = Slots {
            previous: None,
            current: slot_of("0.4.0"),
            checked: Some(7),
            ..started()
        };
        let again = after.again(slot_of("0.4.1"));
        assert_eq!(
            again,
            Slots {
                current: slot_of("0.4.1"),
                fresh: true,
                previous: Some(slot_of("0.4.0")),
                highest: version("0.4.1"),
                checked: Some(7),
            }
        );
        assert_eq!(Slots::parse(&again.to_text()), Ok(again));
    }

    #[test]
    fn slots_go_to_disk_whole_and_a_long_file_is_refused() {
        let folder = TestFolder::new("slots");
        // A temp file left behind by an interrupted write is replaced.
        fs::write(folder.join(TEMP_FILE), b"leftover").expect("a leftover");
        let slots = staged();
        slots.save(&folder).expect("saved");
        let loaded = Slots::load(&folder);
        let leftover = folder.join(TEMP_FILE).exists();
        fs::write(folder.join(FILE), vec![b'#'; MOST_BYTES as usize + 1]).expect("a long file");
        let long = Slots::load(&folder);
        assert_eq!(loaded.expect("loaded"), slots);
        assert!(!leftover);
        assert_eq!(
            long.expect_err("too long").kind(),
            io::ErrorKind::InvalidData
        );
    }

    impl Slots {
        fn with_highest(self, highest: &str) -> Self {
            Self {
                highest: version(highest),
                ..self
            }
        }
    }
}
