//! Ends the trial of a newly installed version (`retrofit_update::trial`; the loader counts the starts). The version
//! passes once the main menu has run for a moment, or a world entered from it has been on screen for as long. Both are
//! measured by the game's own updates on its main thread, which stop in a hung game. A start in which Retrofit stays
//! off, or cannot see the main menu, says nothing about the version and is removed from the count.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use retrofit_update::trial;

use crate::hooks::visit::waited_after;
use crate::log;

/// How long the main menu or a world must run before the version passes: long enough to get past the first frames,
/// which build what Retrofit adds there.
const SECONDS: f32 = 2.0;

static TRIAL: Trial = Trial::new();

struct Trial {
    /// Set while this start can still end the trial; otherwise the menu's update costs a single atomic read.
    open: AtomicBool,
    /// The version's folder.
    dir: OnceLock<PathBuf>,
    /// How long the menu has run, as f32 bits. Only the main thread, which runs the menu, updates it.
    menu_time: AtomicU32,
}

/// Opens the trial of the version in `version_dir`, if the loader has one in progress.
pub fn begin(version_dir: &Path) {
    TRIAL.begin(version_dir);
}

/// Whether this start can still end a trial.
pub fn is_on() -> bool {
    TRIAL.is_on()
}

/// Runs after a main menu update of `dt` seconds.
pub fn at_menu(dt: f32) {
    say(TRIAL.at_menu(dt));
}

/// Runs after a world update; `seconds` is how long the world has been on screen since its loading screen lifted.
pub fn in_world(seconds: f32) {
    say(TRIAL.in_world(seconds));
}

/// Removes this start from the count: it says nothing about the version.
pub fn take_back() {
    say(TRIAL.end(trial::take_back, None));
}

fn say(line: Option<String>) {
    if let Some(line) = line {
        log::line(&line);
    }
}

impl Trial {
    const fn new() -> Self {
        Self {
            open: AtomicBool::new(false),
            dir: OnceLock::new(),
            menu_time: AtomicU32::new(0),
        }
    }

    fn begin(&self, version_dir: &Path) {
        if trial::unfinished(version_dir).is_some()
            && self.dir.set(version_dir.to_path_buf()).is_ok()
        {
            self.open.store(true, Ordering::Release);
        }
    }

    fn is_on(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }

    fn at_menu(&self, dt: f32) -> Option<String> {
        if !self.is_on() {
            return None;
        }
        let time = waited_after(f32::from_bits(self.menu_time.load(Ordering::Relaxed)), dt);
        self.menu_time.store(time.to_bits(), Ordering::Relaxed);
        if time < SECONDS {
            return None;
        }
        self.end(trial::pass, Some("the game got to its main menu"))
    }

    fn in_world(&self, seconds: f32) -> Option<String> {
        if seconds < SECONDS {
            return None;
        }
        self.end(trial::pass, Some("the game got into a world"))
    }

    // Ends the trial for this start with `how`, once. Returns the log line, naming what `passed` it if it passed.
    fn end(&self, how: fn(&Path) -> io::Result<()>, passed: Option<&str>) -> Option<String> {
        if !self.open.swap(false, Ordering::AcqRel) {
            return None;
        }
        let dir = self.dir.get()?;
        match how(dir) {
            Ok(()) => passed
                .map(|why| format!("new version: {why}, so its starts are not counted any more")),
            Err(error) => Some(format!(
                "new version: {} not updated ({error}), so this start counts as one that never got to the main menu",
                retrofit_update::layout::STARTING_FILE
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;
    use retrofit_update::layout;

    use super::*;

    // A folder whose version the loader has started `starts` times, with a trial begun in it.
    fn on_trial(name: &str, starts: usize) -> (TestFolder, Trial) {
        let dir = TestFolder::new(name);
        for _ in 0..starts {
            trial::count(&dir).expect("counted");
        }
        let held = Trial::new();
        held.begin(&dir);
        (dir, held)
    }

    #[test]
    fn a_version_passes_once_the_menu_has_run_for_two_seconds_and_says_so_once() {
        let (dir, held) = on_trial("trial-menu", 2);
        for frame in 1..20 {
            assert_eq!(held.at_menu(0.1), None, "frame {frame}");
            assert_eq!(trial::unfinished(&dir), Some(2));
        }
        // Twenty steps of 0.1 may sum to just under or over 2.0: one more frame settles it.
        let said: Vec<String> = (0..3).filter_map(|_| held.at_menu(0.1)).collect();
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].contains("got to its main menu"), "{said:?}");
        assert_eq!(trial::unfinished(&dir), None);
    }

    #[test]
    fn one_long_frame_is_not_a_menu_that_runs() {
        let (dir, held) = on_trial("trial-frame", 1);
        assert_eq!(held.at_menu(30.0), None);
        assert_eq!(trial::unfinished(&dir), Some(1));
    }

    #[test]
    fn a_world_that_shows_for_two_seconds_passes_without_the_menu() {
        let (dir, held) = on_trial("trial-world", 1);
        assert!(held.is_on());
        assert_eq!(held.in_world(SECONDS - 0.1), None);
        assert_eq!(trial::unfinished(&dir), Some(1));
        let said = held.in_world(SECONDS).expect("passed");
        assert!(said.contains("got into a world"), "{said}");
        assert_eq!(trial::unfinished(&dir), None);
        assert!(!held.is_on());
        assert_eq!(held.in_world(SECONDS * 2.0), None, "once");
    }

    #[test]
    fn a_start_taken_back_is_out_of_the_count_and_cannot_pass_the_version() {
        let (dir, held) = on_trial("trial-off", 2);
        assert_eq!(held.end(trial::take_back, None), None);
        assert_eq!(trial::unfinished(&dir), Some(1));
        assert_eq!(held.in_world(SECONDS), None);
        for _ in 0..30 {
            assert_eq!(held.at_menu(0.1), None);
        }
        assert_eq!(trial::unfinished(&dir), Some(1));
    }

    #[test]
    fn a_version_not_on_trial_leaves_nothing() {
        let (dir, held) = on_trial("trial-none", 0);
        assert!(!held.is_on());
        for _ in 0..30 {
            assert_eq!(held.at_menu(0.1), None);
        }
        assert_eq!(held.in_world(SECONDS), None);
        assert!(!dir.join(layout::STARTING_FILE).exists());
    }

    #[test]
    fn a_file_that_cannot_be_deleted_is_said() {
        let dir = TestFolder::new("trial-held");
        std::fs::create_dir(dir.join(layout::STARTING_FILE)).expect("a folder in its place");
        let held = Trial::new();
        held.begin(&dir);
        let said = held.in_world(SECONDS).expect("a line");
        assert!(said.contains("not updated"), "{said}");
    }
}
