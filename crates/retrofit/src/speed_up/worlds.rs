//! The speed-up row's state, kept per world (`hooks::speed_up_row`). A world the player left it off in starts with
//! the speed-ups off the next time it is entered, in this run or a later one; every other world, and the main menu,
//! starts with them on.
//!
//! A world is identified by its save file, using the path in the game's start info (`hooks::alert` reads it as
//! PlayState starts). `speed-up-off-worlds.txt` in Retrofit's folder lists the worlds left off, one path per line. A
//! game with no save file on this PC (a joined multiplayer world, Play from the World or Tile Builder) has no entry:
//! the row holds there until the world is left, and is not saved. The game's saves are never touched.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use retrofit_update::{disk, layout};
use windows_sys::Win32::Globalization::{CP_ACP, MultiByteToWideChar};

use crate::log;

static WORLDS: Mutex<Option<Worlds>> = Mutex::new(None);

/// Reads the list from Retrofit's `folder` (`DLLModules\Retrofit`). Called once the row is in.
pub fn open(folder: &Path) {
    let (worlds, unread) = Worlds::read(folder);
    if let Some(error) = unread {
        log::line(&format!(
            "speed-up: the list of worlds it is off in was not read ({error}); the row holds in each world until it \
             is left, this run"
        ));
    }
    *lock() = Some(worlds);
}

/// Called as a world starts from `save` (None for a game with no save file). The speed-ups follow the list.
pub fn entered(save: Option<PathBuf>) {
    let off = lock().as_mut().is_some_and(|worlds| worlds.enter(save));
    super::follow_world(!off);
}

/// Called while the main menu runs: no world is loaded, and the speed-ups go back on for the next one.
pub fn at_menu() {
    if let Some(worlds) = lock().as_mut() {
        worlds.leave();
    }
    if super::paused() {
        super::follow_world(true);
    }
}

/// Called when the row is switched in the current world; for a world with a save, the list is updated to match.
/// `_ini` is the row's settings file, which does not hold this list.
pub fn row_switched(_ini: &Path) {
    let off = super::paused();
    let Some(kept) = lock().as_mut().map(|worlds| worlds.keep(off)) else {
        return;
    };
    let line = match kept {
        Kept::NoSave => {
            "speed-up: this game has no save file on this PC, so the row holds until the world is left"
        }
        Kept::Unlisted | Kept::Already => return,
        Kept::Written if off => {
            "speed-up: kept off for this world, the next time it is entered too"
        }
        Kept::Written => "speed-up: kept on for this world again",
        Kept::NotWritten(error) => {
            return log::line(&format!(
                "speed-up: the list of worlds it is off in was not written ({error})"
            ));
        }
    };
    log::line(line);
}

/// Decodes a path stored by the game, as UTF-8 or else in the system code page. None when it is empty or neither.
pub fn path_of(text: &[u8]) -> Option<PathBuf> {
    if text.is_empty() {
        return None;
    }
    if let Ok(text) = std::str::from_utf8(text) {
        return Some(PathBuf::from(text));
    }
    let len = i32::try_from(text.len()).ok()?;
    let mut wide = vec![0u16; text.len()];
    // SAFETY: `text` is `len` bytes, and `wide` has room for `len` UTF-16 units; the conversion yields at most one per
    // byte.
    let written =
        unsafe { MultiByteToWideChar(CP_ACP, 0, text.as_ptr(), len, wide.as_mut_ptr(), len) };
    let written = usize::try_from(written)
        .ok()
        .filter(|&written| written > 0)?;
    Some(PathBuf::from(OsString::from_wide(&wide[..written])))
}

fn lock() -> MutexGuard<'static, Option<Worlds>> {
    WORLDS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The list and the current world.
#[derive(Debug)]
struct Worlds {
    /// The list's file; None when it could not be read, so nothing overwrites it this run.
    file: Option<PathBuf>,
    off: BTreeSet<String>,
    /// The current world's save, as the game spelled its path; None at the menu and in a game with no save.
    current: Option<PathBuf>,
}

/// What switching the row did to the list.
#[derive(Debug, PartialEq, Eq)]
enum Kept {
    /// The world has no save file on this PC.
    NoSave,
    /// The list already had this state.
    Already,
    /// The list could not be read at startup, so it is not written.
    Unlisted,
    Written,
    NotWritten(String),
}

impl Worlds {
    /// The list in `folder`, plus the error if it could not be read.
    fn read(folder: &Path) -> (Self, Option<io::Error>) {
        let path = folder.join(layout::SPEED_UP_OFF_WORLDS_FILE);
        let (file, off, unread) = match fs::read_to_string(&path) {
            Ok(text) => (Some(path), parse(&text), None),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                (Some(path), BTreeSet::new(), None)
            }
            Err(error) => (None, BTreeSet::new(), Some(error)),
        };
        let worlds = Self {
            file,
            off,
            current: None,
        };
        (worlds, unread)
    }

    /// Enters the world saved at `save`. Returns whether the list has it off.
    fn enter(&mut self, save: Option<PathBuf>) -> bool {
        let off = save
            .as_deref()
            .and_then(key)
            .is_some_and(|key| self.off.contains(&key));
        self.current = save;
        off
    }

    fn leave(&mut self) {
        self.current = None;
    }

    /// Records the row's new state for the current world. The save is keyed here rather than when the world starts,
    /// because a new world may have no file on disk until the game first saves it.
    fn keep(&mut self, off: bool) -> Kept {
        let Some(key) = self.current.as_deref().and_then(key) else {
            return Kept::NoSave;
        };
        let changed = if off {
            self.off.insert(key)
        } else {
            self.off.remove(&key)
        };
        let Some(file) = self.file.as_deref() else {
            return Kept::Unlisted;
        };
        if !changed {
            return Kept::Already;
        }
        let staged = file.with_file_name(layout::SPEED_UP_OFF_WORLDS_STAGED_FILE);
        match disk::replace(file, &staged, render(&self.off).as_bytes()) {
            Ok(()) => Kept::Written,
            Err(error) => Kept::NotWritten(error.to_string()),
        }
    }
}

/// A save's key: its canonical full path, so each world gets one line however the game spelled the path. None for a
/// path that is not a file on this PC.
fn key(save: &Path) -> Option<String> {
    let path = fs::canonicalize(save).ok().filter(|path| path.is_file())?;
    path.to_str().map(str::to_owned)
}

fn parse(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

fn render(off: &BTreeSet<String>) -> String {
    off.iter().map(|key| format!("{key}\r\n")).collect()
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    fn save(folder: &Path, name: &str) -> PathBuf {
        let save = folder.join(name);
        fs::write(&save, b"").expect("a save");
        save
    }

    fn listed(folder: &Path) -> String {
        fs::read_to_string(folder.join(layout::SPEED_UP_OFF_WORLDS_FILE)).unwrap_or_default()
    }

    #[test]
    fn the_list_is_one_save_a_line_and_reads_back_as_written() {
        let off = parse("C:\\Save\\a.db\r\n\r\n  C:\\Save\\b.db  \nC:\\Save\\a.db\n");
        assert_eq!(
            off.iter().map(String::as_str).collect::<Vec<_>>(),
            ["C:\\Save\\a.db", "C:\\Save\\b.db"]
        );
        assert_eq!(render(&off), "C:\\Save\\a.db\r\nC:\\Save\\b.db\r\n");
        assert_eq!(parse(&render(&off)), off);
        assert!(parse("").is_empty());
    }

    #[test]
    fn a_save_is_keyed_by_its_file_and_a_path_with_none_has_no_key() {
        let folder = TestFolder::new("worlds-key");
        let keyed = key(&save(&folder, "World.db"));
        assert!(keyed.is_some());
        assert_eq!(
            key(&folder.join(".").join("world.DB")),
            keyed,
            "one world is one key"
        );
        assert_eq!(key(&folder.join("gone.db")), None);
        assert_eq!(key(&folder), None, "a folder is no save");
        assert_eq!(key(Path::new(":memory:")), None);
    }

    #[test]
    fn a_world_left_off_starts_off_again_after_a_restart_and_the_others_on() {
        let folder = TestFolder::new("worlds-restart");
        let a = save(&folder, "a.db");
        let b = save(&folder, "b.db");
        let (mut worlds, unread) = Worlds::read(&folder);
        assert!(unread.is_none(), "no list yet is an empty one");
        assert!(!worlds.enter(Some(a.clone())));
        assert_eq!(worlds.keep(true), Kept::Written);
        assert_eq!(worlds.keep(true), Kept::Already);
        worlds.leave();
        assert_eq!(
            worlds.keep(true),
            Kept::NoSave,
            "nothing is kept at the menu"
        );
        assert!(!worlds.enter(Some(b)), "another world starts on");
        assert!(worlds.enter(Some(a.clone())));

        let (mut restarted, _) = Worlds::read(&folder);
        assert!(restarted.enter(Some(a)));
        assert_eq!(restarted.keep(false), Kept::Written);
        assert_eq!(listed(&folder), "");
    }

    #[test]
    fn a_new_world_is_keyed_once_its_save_is_on_the_disk() {
        let folder = TestFolder::new("worlds-new");
        let (mut worlds, _) = Worlds::read(&folder);
        let new = folder.join("new.db");
        assert!(!worlds.enter(Some(new.clone())));
        fs::write(&new, b"").expect("the game saves it");
        assert_eq!(worlds.keep(true), Kept::Written);
        assert!(listed(&folder).ends_with("new.db\r\n"));
    }

    #[test]
    fn a_game_with_no_save_holds_the_row_unsaved() {
        let folder = TestFolder::new("worlds-nosave");
        let (mut worlds, _) = Worlds::read(&folder);
        assert!(!worlds.enter(None));
        assert_eq!(worlds.keep(true), Kept::NoSave);
        assert!(!worlds.enter(Some(PathBuf::from(":memory:"))));
        assert_eq!(worlds.keep(true), Kept::NoSave);
        assert!(!folder.join(layout::SPEED_UP_OFF_WORLDS_FILE).exists());
    }

    #[test]
    fn a_list_that_cannot_be_read_is_never_overwritten() {
        let folder = TestFolder::new("worlds-unread");
        // A folder where the list should be: it can be neither read nor replaced.
        fs::create_dir(folder.join(layout::SPEED_UP_OFF_WORLDS_FILE)).expect("a folder");
        let (mut worlds, unread) = Worlds::read(&folder);
        assert!(unread.is_some());
        let a = save(&folder, "a.db");
        assert!(!worlds.enter(Some(a.clone())));
        assert_eq!(worlds.keep(true), Kept::Unlisted);
        assert!(worlds.enter(Some(a)), "it holds for this run");
    }

    #[test]
    fn a_failed_write_is_said_and_the_world_stays_off_for_this_run() {
        let folder = TestFolder::new("worlds-unwritten");
        let (mut worlds, _) = Worlds::read(&folder);
        // A folder where the staged copy goes, so the write fails.
        fs::create_dir(folder.join(layout::SPEED_UP_OFF_WORLDS_STAGED_FILE)).expect("a folder");
        let a = save(&folder, "a.db");
        worlds.enter(Some(a.clone()));
        assert!(matches!(worlds.keep(true), Kept::NotWritten(_)));
        assert!(worlds.enter(Some(a)));
    }

    #[test]
    fn a_path_is_read_as_utf8_or_else_in_the_systems_code_page() {
        assert_eq!(path_of(b""), None);
        assert_eq!(
            path_of("C:\\Users\\Тестер\\a.db".as_bytes()),
            Some(PathBuf::from("C:\\Users\\Тестер\\a.db"))
        );
        // Not UTF-8: a code-page byte after the path.
        let decoded = path_of(b"C:\\a.db\xc0").expect("a path");
        assert!(
            decoded.to_string_lossy().starts_with("C:\\a.db"),
            "{decoded:?}"
        );
    }
}
