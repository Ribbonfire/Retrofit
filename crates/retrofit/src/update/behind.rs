//! Detects a Steam client that keeps an outdated copy of the Workshop item.
//!
//! Steam can keep an old copy through many starts while the item's state reports nothing pending: one client stayed
//! on 0.7.0 with state 0x5 while the item had 0.7.1, until unsubscribing and subscribing again fetched it. So every
//! look compares the version on disk with the one the item's metadata names (publishing writes `version <v>` there;
//! the item's update time is no help, since it also moves when only the page is edited). The time Steam was first
//! seen behind, and the copy it had then, are recorded in the Retrofit folder so the wait counts across starts.
//! Between looks Steam is still asked to download the item ([`super::watch`]).
//!
//! Once Steam has been behind for an hour and accepted the last download request, the main menu tells the player
//! what to do, once per start. While Steam's state says the download is in progress, or Retrofit has stopped Workshop
//! downloads in this run, the notice waits up to three hours, so a state stuck there cannot suppress it for good. This
//! module never touches the subscription.

use std::convert;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use retrofit_ugc::steam::{Polled, Query, Steam};
use retrofit_update::layout;
use retrofit_update::version::Version;
use retrofit_update::workshop::{self, Presence};

use crate::hooks::main_menu;
use crate::hooks::outbox::Shown;
use crate::notice::Notice;
use crate::steam;
use crate::steam::ugc::GameSteam;

/// How long Steam must be behind before the player is told.
const TELL_AFTER_SECS: u64 = 60 * 60;
/// The longest the notice waits while Steam reports the download in progress or Retrofit has stopped downloads.
const HOLD_AT_MOST_SECS: u64 = 3 * 60 * 60;
/// Steam's answer about the item is polled this often, at most `MOST_POLLS` times (20 s in all).
const POLL_EVERY: Duration = Duration::from_millis(250);
const MOST_POLLS: u32 = 80;

/// Steam's copy of the item compared with the published version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gap {
    /// Steam has the published version or a newer one.
    Even,
    /// The item has `published`; Steam's copy on disk is `disk`.
    Behind { disk: Version, published: Version },
}

impl Gap {
    fn of(disk: Version, published: Version) -> Self {
        if disk < published {
            Self::Behind { disk, published }
        } else {
            Self::Even
        }
    }
}

/// Checks at each look whether Steam is behind the Workshop item.
pub(super) struct Behind {
    release: PathBuf,
    item: u64,
    steam: Option<GameSteam>,
    judge: Judge,
}

impl Behind {
    /// The wait across starts is recorded in the Retrofit folder `folder`.
    pub(super) fn new(release: &Path, item: u64, folder: &Path) -> Self {
        Self {
            release: release.to_path_buf(),
            item,
            steam: None,
            judge: Judge::new(folder),
        }
    }

    /// One look at `now` (Unix seconds); `asked` is whether Steam accepted the download request made just before.
    /// Log lines go to `say`, and once the notice is due the player is told through `post`. Steam is not queried
    /// before the main menu has run (the game has started Steam by then), nor while the item's folder holds no copy
    /// signed for this build.
    pub(super) fn look(
        &mut self,
        now: u64,
        asked: bool,
        say: impl FnMut(&str),
        post: impl FnOnce(Notice, Option<Shown>) -> Result<String, String>,
    ) {
        if !main_menu::has_run() {
            return;
        }
        let Presence::Present { manifest, .. } = workshop::presence(&self.release, self.item)
        else {
            return;
        };
        let (steam, item) = (&mut self.steam, self.item);
        let held = held(item);
        self.judge.see(
            manifest.version,
            || published(steam, item),
            Look { now, asked, held },
            say,
            post,
        );
    }
}

// Why an old copy is not Steam's fault yet, if so: it is downloading the item, or Retrofit stopped its downloads.
fn held(item: u64) -> Option<&'static str> {
    if steam::downloads_stopped() {
        Some("Retrofit has stopped the Workshop's downloads in this run")
    } else if matches!(steam::item_state(item), Ok(Some(state)) if state & steam::COMING != 0) {
        Some("Steam's state says it is bringing the item")
    } else {
        None
    }
}

// The version the item's metadata names, queried on this thread. `steam` is found on first use and kept.
fn published(steam: &mut Option<GameSteam>, item: u64) -> Result<Version, String> {
    let steam = match steam.take() {
        Some(found) => steam.insert(found),
        None => steam.insert(GameSteam::find()?),
    };
    let query = (steam.metadata_query(item)).ok_or("Steam made no query for the item")?;
    let metadata = answer(steam, query);
    steam.release(query);
    steam::release_thread_memory();
    let metadata = metadata?.ok_or("Steam gave no readable metadata for the item")?;
    published_in(&metadata).ok_or_else(|| "the item's metadata names no version".to_owned())
}

// The item's metadata, once Steam has answered `query`.
fn answer(steam: &mut GameSteam, query: Query) -> Result<Option<String>, String> {
    let call = (steam.send(query)).ok_or("Steam did not send the query for the item")?;
    for _ in 0..MOST_POLLS {
        thread::sleep(POLL_EVERY);
        match steam.poll_page(call) {
            Polled::Pending => {}
            Polled::Failed(why) => return Err(why),
            Polled::Done(_) => return Ok(steam.metadata(query)),
        }
    }
    Err("Steam did not answer about the item in 20 s".to_owned())
}

// The version in an item's metadata: its `version <v>` line, as in the update manifest.
fn published_in(metadata: &str) -> Option<Version> {
    metadata
        .lines()
        .find_map(|line| line.strip_prefix("version "))
        .and_then(|version| version.trim().parse().ok())
}

/// One look: its time, whether Steam accepted the download request made just before it, and why Steam is not to
/// blame yet, if it isn't.
#[derive(Clone, Copy)]
struct Look {
    now: u64,
    asked: bool,
    held: Option<&'static str>,
}

/// What one start's looks conclude about Steam's copy.
struct Judge {
    lag: Lag,
    /// Why the last look had no published version to compare with, so each reason is logged once.
    unknown: Option<String>,
}

impl Judge {
    fn new(folder: &Path) -> Self {
        Self {
            lag: Lag::new(folder),
            unknown: None,
        }
    }

    // Compares `disk`, the version of Steam's copy, with the one `published` asks Steam for.
    fn see(
        &mut self,
        disk: Version,
        published: impl FnOnce() -> Result<Version, String>,
        look: Look,
        mut say: impl FnMut(&str),
        post: impl FnOnce(Notice, Option<Shown>) -> Result<String, String>,
    ) {
        let published = match published() {
            Ok(published) => published,
            Err(why) => {
                if self.unknown.as_ref() != Some(&why) {
                    say(&format!(
                        "workshop: Steam's copy of the item not held to the item's version ({why})"
                    ));
                }
                self.unknown = Some(why);
                return;
            }
        };
        self.unknown = None;
        for line in self.lag.see(Gap::of(disk, published), look, post) {
            say(&line);
        }
    }
}

/// How long Steam has been behind, across starts, and what this start has logged and posted.
struct Lag {
    file: PathBuf,
    /// When Steam was first seen behind and which copy it had then, once this start has read or written them.
    since: Option<(u64, Version)>,
    /// The last gap logged, so each is logged once.
    said: Option<(Version, Version)>,
    told: bool,
    /// The last reason logged for holding back a due notice.
    held_said: Option<&'static str>,
}

impl Lag {
    fn new(folder: &Path) -> Self {
        Self {
            file: folder.join(layout::STEAM_BEHIND_FILE),
            since: None,
            said: None,
            told: false,
            held_said: None,
        }
    }

    // Takes one look's `gap` and returns the lines to log. The player is told through `post` once per start, after
    // Steam has been behind for an hour with the same copy and accepted the last download request; while Steam is not
    // to blame yet, after three hours. A newer published version with the same copy on disk keeps the wait running; a
    // different copy on disk starts a new one.
    fn see(
        &mut self,
        gap: Gap,
        look: Look,
        post: impl FnOnce(Notice, Option<Shown>) -> Result<String, String>,
    ) -> Vec<String> {
        let Gap::Behind { disk, published } = gap else {
            return self.caught_up(look.now).into_iter().collect();
        };
        let mut lines = Vec::new();
        let kept = self.since.or_else(|| since_in(&self.file));
        let since = match kept {
            Some((since, copy)) if copy == disk && since <= look.now => since,
            _ => {
                if let Err(error) = fs::write(&self.file, format!("{} {disk}", look.now)) {
                    lines.push(format!(
                        "workshop: {} not written ({error}), so the wait counts from this start",
                        self.file.display()
                    ));
                }
                look.now
            }
        };
        self.since = Some((since, disk));
        let waited = look.now - since;
        if self.said != Some((disk, published)) {
            self.said = Some((disk, published));
            lines.push(format!(
                "workshop: Steam has {disk} of the item on disk, the item has {published}; behind for {}, and Steam \
                 is asked to download it between looks",
                span(waited)
            ));
        }
        if self.told || !look.asked || waited < TELL_AFTER_SECS {
            return lines;
        }
        match look.held.filter(|_| waited < HOLD_AT_MOST_SECS) {
            None => {
                self.told = true;
                lines.push(format!(
                    "{} (Steam behind for {})",
                    post(Notice::SteamBehind, None).unwrap_or_else(convert::identity),
                    span(waited)
                ));
            }
            Some(why) if self.held_said != Some(why) => {
                self.held_said = Some(why);
                lines.push(format!(
                    "workshop: Steam behind for {}, not told while {why} (until 3 h behind)",
                    span(waited)
                ));
            }
            Some(_) => {}
        }
        lines
    }

    // Steam has the published version: ends the wait, if any, and deletes the file whatever it holds.
    fn caught_up(&mut self, now: u64) -> Option<String> {
        self.said = None;
        let since = self.since.take().or_else(|| since_in(&self.file));
        let removed = fs::remove_file(&self.file);
        let absent = matches!(&removed, Err(error) if error.kind() == ErrorKind::NotFound);
        let mut line = match since {
            Some((since, _)) => format!(
                "workshop: Steam has the item's version now, after {} behind",
                span(now.saturating_sub(since))
            ),
            // No wait in this start, and none recorded by an earlier one.
            None if absent => return None,
            None => "workshop: Steam has the item's version now".to_owned(),
        };
        if let Err(error) = removed
            && !absent
        {
            line.push_str(&format!("; {} not deleted ({error})", self.file.display()));
        }
        Some(line)
    }
}

/// The time and copy recorded in `file`, if it holds them.
fn since_in(file: &Path) -> Option<(u64, Version)> {
    let text = fs::read_to_string(file).ok()?;
    let (since, copy) = text.trim().split_once(' ')?;
    Some((since.parse().ok()?, copy.parse().ok()?))
}

/// `seconds` formatted as a wait for the log.
fn span(seconds: u64) -> String {
    let minutes = seconds / 60;
    match minutes {
        0 => "under a minute".to_owned(),
        1..60 => format!("{minutes} min"),
        _ => format!("{} h {} min", minutes / 60, minutes % 60),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use retrofit_testfolder::TestFolder;

    use super::*;

    const NOW: u64 = 1_797_463_829;
    const HOUR: u64 = 60 * 60;

    fn version(text: &str) -> Version {
        text.parse().expect("a version")
    }

    fn behind() -> Gap {
        Gap::of(version("0.7.0"), version("0.7.1"))
    }

    fn at(now: u64) -> Look {
        Look {
            now,
            asked: true,
            held: None,
        }
    }

    fn keep(folder: &Path, text: &str) {
        fs::write(folder.join(layout::STEAM_BEHIND_FILE), text).expect("the kept wait");
    }

    fn kept(folder: &Path) -> Option<(u64, Version)> {
        since_in(&folder.join(layout::STEAM_BEHIND_FILE))
    }

    /// Runs `lag` over `looks`; returns each look's lines and the notices posted.
    fn run(lag: &mut Lag, looks: &[(Gap, Look)]) -> (Vec<Vec<String>>, Vec<Notice>) {
        let posted = RefCell::new(Vec::new());
        let lines = looks
            .iter()
            .map(|&(gap, look)| {
                lag.see(gap, look, |notice, shown| {
                    assert!(shown.is_none());
                    posted.borrow_mut().push(notice);
                    Ok("notice: posted".to_owned())
                })
            })
            .collect();
        (lines, posted.into_inner())
    }

    #[test]
    fn only_an_older_copy_on_disk_is_behind() {
        assert_eq!(
            behind(),
            Gap::Behind {
                disk: version("0.7.0"),
                published: version("0.7.1")
            }
        );
        assert_eq!(Gap::of(version("0.7.1"), version("0.7.1")), Gap::Even);
        assert_eq!(Gap::of(version("0.8.0"), version("0.7.1")), Gap::Even);
    }

    #[test]
    fn the_metadata_names_the_version_on_its_version_line() {
        assert_eq!(published_in("version 0.7.2"), Some(version("0.7.2")));
        assert_eq!(
            published_in("product retrofit\nversion 1.10.0\n"),
            Some(version("1.10.0"))
        );
        for metadata in ["", "0.7.2", "versions 0.7.2", "version x", "Version 0.7.2"] {
            assert_eq!(published_in(metadata), None, "{metadata:?}");
        }
    }

    #[test]
    fn a_wait_is_said_in_minutes_and_hours() {
        assert_eq!(span(59), "under a minute");
        assert_eq!(span(60), "1 min");
        assert_eq!(span(HOUR - 1), "59 min");
        assert_eq!(span(HOUR), "1 h 0 min");
        assert_eq!(span(30 * HOUR + 5 * 60), "30 h 5 min");
    }

    #[test]
    fn steam_behind_is_kept_and_said_once_and_told_after_an_hour_once() {
        let folder = TestFolder::new("behind-told");
        let mut lag = Lag::new(&folder);
        let (lines, posted) = run(
            &mut lag,
            &[
                (behind(), at(NOW)),
                (behind(), at(NOW + 5 * 60)),
                (behind(), at(NOW + HOUR)),
                (behind(), at(NOW + HOUR + 5 * 60)),
            ],
        );
        assert_eq!(
            lines[0],
            [
                "workshop: Steam has 0.7.0 of the item on disk, the item has 0.7.1; behind for under a minute, and \
              Steam is asked to download it between looks"
            ]
        );
        assert!(lines[1].is_empty(), "{lines:?}");
        assert_eq!(lines[2], ["notice: posted (Steam behind for 1 h 0 min)"]);
        assert!(lines[3].is_empty(), "{lines:?}");
        assert_eq!(posted, [Notice::SteamBehind]);
        assert_eq!(kept(&folder), Some((NOW, version("0.7.0"))));
    }

    #[test]
    fn a_wait_from_an_earlier_start_counts_and_is_told_only_once_steam_was_asked_at_this_one() {
        let folder = TestFolder::new("behind-earlier");
        keep(&folder, &format!("{} 0.7.0", NOW - 2 * HOUR));
        let mut lag = Lag::new(&folder);
        let first = Look {
            asked: false,
            ..at(NOW)
        };
        let (lines, posted) = run(&mut lag, &[(behind(), first), (behind(), at(NOW + 5 * 60))]);
        assert!(lines[0][0].contains("behind for 2 h 0 min"), "{lines:?}");
        assert_eq!(lines[0].len(), 1, "not told before Steam was asked");
        assert_eq!(lines[1], ["notice: posted (Steam behind for 2 h 5 min)"]);
        assert_eq!(posted, [Notice::SteamBehind]);
    }

    #[test]
    fn a_newer_version_while_steam_keeps_the_same_copy_keeps_the_wait() {
        let folder = TestFolder::new("behind-newer");
        let mut lag = Lag::new(&folder);
        let newer = Gap::of(version("0.7.0"), version("0.7.2"));
        let (lines, _) = run(&mut lag, &[(behind(), at(NOW)), (newer, at(NOW + 10 * 60))]);
        assert!(
            lines[1][0].starts_with(
                "workshop: Steam has 0.7.0 of the item on disk, the item has 0.7.2; behind for 10 min"
            ),
            "{lines:?}"
        );
        assert_eq!(kept(&folder), Some((NOW, version("0.7.0"))));
    }

    #[test]
    fn a_due_notice_waits_while_steam_brings_the_item_or_downloads_are_stopped_and_each_reason_is_said_once()
     {
        let folder = TestFolder::new("behind-held");
        let mut lag = Lag::new(&folder);
        let held = |now, why| Look {
            held: Some(why),
            ..at(now)
        };
        let (lines, posted) = run(
            &mut lag,
            &[
                (behind(), at(NOW)),
                (behind(), held(NOW + HOUR, "it is coming")),
                (behind(), held(NOW + HOUR + 5 * 60, "it is coming")),
                (behind(), held(NOW + HOUR + 10 * 60, "downloads stopped")),
                (behind(), at(NOW + HOUR + 15 * 60)),
            ],
        );
        assert_eq!(
            lines[1],
            [
                "workshop: Steam behind for 1 h 0 min, not told while it is coming (until 3 h behind)"
            ]
        );
        assert!(lines[2].is_empty(), "said once: {lines:?}");
        assert_eq!(
            lines[3],
            [
                "workshop: Steam behind for 1 h 10 min, not told while downloads stopped (until 3 h behind)"
            ],
            "another reason is said too"
        );
        assert_eq!(lines[4], ["notice: posted (Steam behind for 1 h 15 min)"]);
        assert_eq!(posted, [Notice::SteamBehind]);
    }

    #[test]
    fn a_steam_stuck_saying_it_brings_the_item_is_told_at_three_hours() {
        let folder = TestFolder::new("behind-stuck");
        let mut lag = Lag::new(&folder);
        let stuck = |now| Look {
            held: Some("it is coming"),
            ..at(now)
        };
        let (lines, posted) = run(
            &mut lag,
            &[
                (behind(), stuck(NOW)),
                (behind(), stuck(NOW + 3 * HOUR - 1)),
                (behind(), stuck(NOW + 3 * HOUR)),
            ],
        );
        assert!(lines[1][0].contains("not told"), "{lines:?}");
        assert_eq!(lines[2], ["notice: posted (Steam behind for 3 h 0 min)"]);
        assert_eq!(posted, [Notice::SteamBehind]);
    }

    #[test]
    fn a_wait_whose_file_could_not_be_written_still_ends_with_a_line() {
        let folder = TestFolder::new("behind-unwritten");
        let mut lag = Lag::new(&folder.join("gone"));
        let (lines, _) = run(
            &mut lag,
            &[(behind(), at(NOW)), (Gap::Even, at(NOW + 20 * 60))],
        );
        assert!(lines[0][0].contains("not written"), "{lines:?}");
        assert_eq!(
            lines[1],
            ["workshop: Steam has the item's version now, after 20 min behind"]
        );
    }

    #[test]
    fn a_wait_kept_for_another_copy_starts_again() {
        let folder = TestFolder::new("behind-other-copy");
        // Steam was once stuck on 0.7.0 and caught up while no look ran; now 0.7.2 is out.
        keep(&folder, &format!("{} 0.7.0", NOW - 48 * HOUR));
        let mut lag = Lag::new(&folder);
        let gap = Gap::of(version("0.7.1"), version("0.7.2"));
        let (lines, posted) = run(&mut lag, &[(gap, at(NOW)), (gap, at(NOW + 5 * 60))]);
        assert!(
            lines[0][0].contains("behind for under a minute"),
            "{lines:?}"
        );
        assert!(posted.is_empty());
        assert_eq!(kept(&folder), Some((NOW, version("0.7.1"))));
    }

    #[test]
    fn steam_catching_up_ends_the_wait_and_a_new_one_is_not_told_again_this_start() {
        let folder = TestFolder::new("behind-caught-up");
        let mut lag = Lag::new(&folder);
        let (lines, posted) = run(
            &mut lag,
            &[
                (behind(), at(NOW)),
                (behind(), at(NOW + HOUR)),
                (Gap::Even, at(NOW + HOUR + 5 * 60)),
                (Gap::Even, at(NOW + HOUR + 10 * 60)),
            ],
        );
        assert_eq!(
            lines[2],
            ["workshop: Steam has the item's version now, after 1 h 5 min behind"]
        );
        assert!(lines[3].is_empty(), "{lines:?}");
        assert_eq!(kept(&folder), None);
        assert!(!folder.join(layout::STEAM_BEHIND_FILE).exists());
        let (lines, posted_again) = run(
            &mut lag,
            &[
                (behind(), at(NOW + 3 * HOUR)),
                (behind(), at(NOW + 5 * HOUR)),
            ],
        );
        assert!(
            lines[0][0].contains("behind for under a minute"),
            "{lines:?}"
        );
        assert!(lines[1].is_empty(), "told once a start");
        assert_eq!((posted.len(), posted_again.len()), (1, 0));
    }

    #[test]
    fn no_wait_says_nothing_and_one_kept_from_an_earlier_start_ends_when_steam_has_caught_up() {
        let folder = TestFolder::new("behind-none");
        let (lines, _) = run(&mut Lag::new(&folder), &[(Gap::Even, at(NOW))]);
        assert!(lines[0].is_empty(), "{lines:?}");
        keep(&folder, &format!("{} 0.7.0", NOW - 20 * 60));
        let (lines, posted) = run(&mut Lag::new(&folder), &[(Gap::Even, at(NOW))]);
        assert_eq!(
            lines[0],
            ["workshop: Steam has the item's version now, after 20 min behind"]
        );
        assert!(posted.is_empty());
    }

    #[test]
    fn a_broken_file_starts_the_wait_now_and_goes_when_steam_has_caught_up() {
        let folder = TestFolder::new("behind-broken");
        for broken in ["not a time", "1797463829", "x 0.7.0", ""] {
            keep(&folder, broken);
            let (lines, _) = run(&mut Lag::new(&folder), &[(behind(), at(NOW))]);
            assert!(
                lines[0][0].contains("behind for under a minute"),
                "{broken:?}"
            );
            assert_eq!(kept(&folder), Some((NOW, version("0.7.0"))), "{broken:?}");
            keep(&folder, broken);
            let (lines, _) = run(&mut Lag::new(&folder), &[(Gap::Even, at(NOW))]);
            assert_eq!(
                lines[0],
                ["workshop: Steam has the item's version now"],
                "{broken:?}"
            );
            assert!(
                !folder.join(layout::STEAM_BEHIND_FILE).exists(),
                "{broken:?}"
            );
        }
    }

    #[test]
    fn a_time_kept_ahead_of_the_clock_starts_the_wait_again() {
        let folder = TestFolder::new("behind-clock");
        keep(&folder, &format!("{} 0.7.0", NOW + HOUR));
        let mut lag = Lag::new(&folder);
        let (lines, posted) = run(&mut lag, &[(behind(), at(NOW)), (behind(), at(NOW + HOUR))]);
        assert!(
            lines[0][0].contains("behind for under a minute"),
            "{lines:?}"
        );
        assert_eq!(lines[1], ["notice: posted (Steam behind for 1 h 0 min)"]);
        assert_eq!(posted, [Notice::SteamBehind]);
    }

    #[test]
    fn a_reason_steam_gave_no_version_is_said_once_and_a_version_resumes_the_judging() {
        let folder = TestFolder::new("behind-judge");
        let mut judge = Judge::new(&folder);
        let said = RefCell::new(Vec::new());
        let mut look = |published: Result<Version, String>, now: u64| {
            judge.see(
                version("0.7.0"),
                || published,
                at(now),
                |line| said.borrow_mut().push(line.to_owned()),
                |_, _| Ok("notice: posted".to_owned()),
            );
        };
        let no_version = || Err("the item's metadata names no version".to_owned());
        look(no_version(), NOW);
        look(no_version(), NOW + 5 * 60);
        look(Ok(version("0.7.1")), NOW + 10 * 60);
        look(no_version(), NOW + 15 * 60);
        let said = said.into_inner();
        assert_eq!(said.len(), 3, "{said:?}");
        assert_eq!(
            said[0],
            "workshop: Steam's copy of the item not held to the item's version (the item's metadata names no version)"
        );
        assert!(said[1].starts_with("workshop: Steam has 0.7.0"), "{said:?}");
        assert_eq!(said[2], said[0]);
    }
}
