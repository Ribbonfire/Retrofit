//! The trial of a newly installed core version, counted in `DLLModules\Retrofit\<version>\retrofit.starting`.
//!
//! A version new to this install is on trial until the game has shown its main menu, or a world, with it. The loader
//! adds the start to the count in the file before it runs the core, and the core deletes the file once the menu is up;
//! after that no start counts. A version that fails to get there [`MOST`] times in a row falls back to the previous
//! one (see `slots`). This catches hangs and faults in the game's own code, neither of which leaves a crash marker.
//!
//! Only the way to the menu is judged. How a session ends says nothing about Retrofit: SM RTX ends the process inside
//! its own detach, so a rule that waited for a clean exit would reject a version that works. A game the
//! player closes before the menu looks the same as a hang, and counts.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use crate::{disk, layout};

/// Consecutive starts that may end before the main menu; the next start runs the previous version.
pub const MOST: u8 = 3;
/// Read limit for the file; anything longer was not written by the loader.
const MOST_BYTES: u64 = 8;

/// The rollback reason as the log and the crash marker give it. [`gave_up`] recognises the marker by these exact words,
/// and loaders of other versions write them too, so they must not change.
pub fn reason() -> String {
    format!("the game did not get to its main menu in {MOST} starts in a row")
}

/// The number of consecutive starts that ended before the main menu while the version in `dir` is on trial, or `None`
/// when it is not on trial. An unreadable count reads as 0, so a doubt never costs a working version its place.
pub fn unfinished(dir: &Path) -> Option<u8> {
    match disk::read_at_most(&dir.join(layout::STARTING_FILE), MOST_BYTES) {
        Ok(bytes) => Some(
            std::str::from_utf8(&bytes)
                .ok()
                .and_then(|text| text.trim().parse().ok())
                .unwrap_or(0),
        ),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(_) => Some(0),
    }
}

/// Counts the start that is about to run the version in `dir`, beginning its trial if it is not on one.
pub fn count(dir: &Path) -> io::Result<()> {
    write(dir, unfinished(dir).unwrap_or(0).saturating_add(1))
}

/// Removes the current start from the count, for a start that cannot show whether the version in `dir` reaches the
/// menu.
pub fn take_back(dir: &Path) -> io::Result<()> {
    unfinished(dir).map_or(Ok(()), |count| write(dir, count.saturating_sub(1)))
}

/// Ends the trial of the version in `dir` once the game has reached its main menu or shown a world with it.
pub fn pass(dir: &Path) -> io::Result<()> {
    match fs::remove_file(dir.join(layout::STARTING_FILE)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Whether the version in `dir` was rolled back because its starts never reached the main menu: the count has reached
/// [`MOST`], and the crash marker, if any, is the loader's for that reason rather than a fault in the version's code.
pub fn gave_up(dir: &Path) -> bool {
    let reason = reason();
    let marker = disk::read_at_most(&dir.join(layout::CRASH_MARKER_FILE), reason.len() as u64);
    let for_that = match marker {
        Ok(words) => words == reason.as_bytes(),
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    };
    for_that && unfinished(dir).is_some_and(|starts| starts >= MOST)
}

// Flushed, so a start that takes the whole PC down still counts.
fn write(dir: &Path, count: u8) -> io::Result<()> {
    let mut file = File::create(dir.join(layout::STARTING_FILE))?;
    file.write_all(count.to_string().as_bytes())?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    #[test]
    fn starts_are_counted_until_the_menu_ends_the_trial() {
        let dir = TestFolder::new("trial");
        assert_eq!(unfinished(&dir), None, "not on trial");
        for start in 1..=4 {
            count(&dir).expect("counted");
            assert_eq!(unfinished(&dir), Some(start));
        }
        pass(&dir).expect("passed");
        assert_eq!(unfinished(&dir), None);
        pass(&dir).expect("nothing left to end");
    }

    #[test]
    fn a_start_taken_back_leaves_the_version_on_trial_with_the_count_before_it() {
        let dir = TestFolder::new("trial-back");
        take_back(&dir).expect("not on trial");
        assert_eq!(unfinished(&dir), None, "and it starts none");
        count(&dir).expect("counted");
        take_back(&dir).expect("taken back");
        assert_eq!(unfinished(&dir), Some(0));
        take_back(&dir).expect("nothing to take");
        assert_eq!(unfinished(&dir), Some(0));
    }

    #[test]
    fn a_version_gave_up_by_its_count_unless_its_marker_says_it_faulted() {
        let dir = TestFolder::new("trial-gave-up");
        let marker = dir.join(layout::CRASH_MARKER_FILE);
        assert_eq!(
            reason(),
            "the game did not get to its main menu in 3 starts in a row",
            "loaders in the field write these words"
        );
        assert!(!gave_up(&dir), "never on trial");
        for start in 1..MOST {
            count(&dir).expect("counted");
            assert!(!gave_up(&dir), "{start} starts");
        }
        count(&dir).expect("counted");
        assert!(gave_up(&dir), "its marker could not be written");
        fs::write(&marker, reason()).expect("the loader's marker");
        assert!(gave_up(&dir));
        for other in ["access violation at 0x10", "", &format!("{}s", reason())] {
            fs::write(&marker, other).expect("another marker");
            assert!(!gave_up(&dir), "{other:?}");
        }
        fs::write(&marker, reason()).expect("the loader's marker");
        pass(&dir).expect("passed");
        assert!(!gave_up(&dir), "no count");
    }

    #[test]
    fn a_file_that_holds_no_count_is_no_start_so_far() {
        let dir = TestFolder::new("trial-torn");
        let file = dir.join(layout::STARTING_FILE);
        for torn in ["", "three", "-1", "256", "333333333"] {
            fs::write(&file, torn).expect("a file");
            assert_eq!(unfinished(&dir), Some(0), "{torn:?}");
        }
        fs::write(&file, b"2\r\n").expect("a file");
        assert_eq!(unfinished(&dir), Some(2));
        fs::write(&file, b"255").expect("a file");
        count(&dir).expect("counted");
        assert_eq!(unfinished(&dir), Some(255), "never round to 0");
    }
}
