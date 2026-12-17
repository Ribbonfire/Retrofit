//! The game's folder and whether the game runs.

use std::mem;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

use retrofit_update::layout::GAME_EXE;
use retrofit_update::workshop;

use crate::pinned;
use crate::steam;

// Where a library keeps the game when its appmanifest cannot be read.
const USUAL_FOLDER: &str = r"steamapps\common\Scrap Mechanic";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    folder: PathBuf,
    // The folder as a Steam library names it, links not followed. Steam starts the game from there, so the core looks
    // for the Workshop item beside it. Same as `folder` when no library names it.
    listed: PathBuf,
}

impl Game {
    /// The game in `folder` (the `Scrap Mechanic` folder or its `Release` subfolder), stored as the file system names
    /// it: absolute, with any link on the way followed.
    pub fn at(folder: &Path) -> Result<Self> {
        Self::at_in(folder, &steam::libraries())
    }

    // `at`, with `libraries` searched for a library path that links to the game's folder.
    fn at_in(folder: &Path, libraries: &[PathBuf]) -> Result<Self> {
        let given = if folder
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("Release"))
        {
            folder.parent().unwrap_or(folder)
        } else {
            folder
        };
        let missing = || format!("{} has no Release\\{GAME_EXE}", given.display());
        let Ok(folder) = pinned::final_path(given) else {
            bail!(missing());
        };
        if !folder.join("Release").join(GAME_EXE).is_file() {
            bail!(missing());
        }
        let listed = listed(given, &folder, libraries);
        Ok(Self { folder, listed })
    }

    /// The game in the first Steam library that holds it.
    pub fn find() -> Result<Self> {
        let libraries = steam::libraries();
        if libraries.is_empty() {
            bail!("Steam's folder is not in the registry");
        }
        Self::find_in(&libraries)
    }

    fn find_in(libraries: &[PathBuf]) -> Result<Self> {
        app_folders(libraries)
            .find_map(|folder| Self::at_in(&folder, libraries).ok())
            .context("no Steam library holds Scrap Mechanic")
    }

    /// The `Scrap Mechanic` folder.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The folder holding the exe, its runtime DLLs and `DLLModules`.
    pub fn release(&self) -> PathBuf {
        self.folder.join("Release")
    }

    pub fn dll_modules(&self) -> PathBuf {
        self.release().join("DLLModules")
    }

    /// The `Release` folder as a Steam library names it, which the Workshop item is found from.
    pub fn listed_release(&self) -> PathBuf {
        self.listed.join("Release")
    }
}

// Where the libraries may hold the game: each appmanifest's folder, then each library's usual folder, where an
// install Steam no longer knows about may also be.
fn app_folders(libraries: &[PathBuf]) -> impl Iterator<Item = PathBuf> {
    let by_manifest =
        (libraries.iter()).filter_map(|library| steam::app_folder(library, workshop::APP_ID));
    by_manifest.chain(libraries.iter().map(|library| library.join(USUAL_FOLDER)))
}

// The game's folder as a library names it: `folder` (links followed) or the path it was `given` as, if either is in a
// library; else the library folder that links to `folder`; else `folder`. A game moved with a junction is still
// started, and its items kept, through the library's path.
fn listed(given: &Path, folder: &Path, libraries: &[PathBuf]) -> PathBuf {
    let in_library = |path: &Path| workshop::in_library(&path.join("Release"));
    if in_library(folder) {
        return folder.to_path_buf();
    }
    if let Ok(given) = std::path::absolute(given)
        && in_library(&given)
    {
        return given;
    }
    app_folders(libraries)
        .find(|candidate| {
            in_library(candidate)
                && pinned::final_path(candidate).is_ok_and(|found| found == folder)
        })
        .unwrap_or_else(|| folder.to_path_buf())
}

/// Whether a process of the game runs, in any session of any user.
pub fn running() -> Result<bool> {
    // SAFETY: a plain kernel32 call; the snapshot handle is closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        bail!(
            "the process list could not be read ({})",
            std::io::Error::last_os_error()
        );
    }
    let mut entry = PROCESSENTRY32W {
        dwSize: mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = false;
    // SAFETY: an open snapshot and an entry whose dwSize is its own size, as the calls require.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more && !found {
        found = exe_name(&entry.szExeFile).eq_ignore_ascii_case(GAME_EXE);
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    // SAFETY: the snapshot opened above, closed once.
    unsafe { CloseHandle(snapshot) };
    Ok(found)
}

fn exe_name(field: &[u16]) -> String {
    let end = field.iter().position(|&c| c == 0).unwrap_or(field.len());
    String::from_utf16_lossy(&field[..end])
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    fn temp_game(name: &str) -> (TestFolder, PathBuf) {
        let root = TestFolder::new(name);
        let folder = root.join("Scrap Mechanic");
        std::fs::create_dir_all(folder.join("Release")).expect("a temp game folder");
        std::fs::write(folder.join("Release").join(GAME_EXE), b"").expect("a stand-in exe");
        let folder = pinned::final_path(&folder).expect("its final path");
        (root, folder)
    }

    #[test]
    fn the_game_folder_or_its_release_folder_both_name_the_game() {
        let (_root, folder) = temp_game("at");
        for given in [folder.clone(), folder.join("Release")] {
            let game = Game::at(&given).expect("the game");
            assert_eq!(game.folder(), folder);
            assert_eq!(game.release(), folder.join("Release"));
            assert_eq!(
                game.dll_modules(),
                folder.join("Release").join("DLLModules")
            );
        }
    }

    #[test]
    fn a_folder_without_the_exe_is_refused() {
        let root = TestFolder::new("missing");
        let empty = root.join("empty");
        std::fs::create_dir_all(&empty).expect("an empty folder");
        assert!(Game::at(&empty).is_err());
    }

    #[test]
    fn a_game_in_a_later_library_is_found_by_its_appmanifest_or_the_usual_folder() {
        let root = TestFolder::new("libraries");
        let [first, second, third] = ["first", "second", "third"].map(|name| root.join(name));
        std::fs::create_dir_all(first.join("steamapps")).expect("a library without the game");
        let renamed = second.join(r"steamapps\common\SM renamed");
        std::fs::create_dir_all(renamed.join("Release")).expect("a renamed game folder");
        std::fs::write(renamed.join("Release").join(GAME_EXE), b"").expect("a stand-in exe");
        std::fs::write(
            second.join(r"steamapps\appmanifest_387990.acf"),
            "\"AppState\"\n{\n\t\"installdir\"\t\t\"SM renamed\"\n}\n",
        )
        .expect("a stand-in appmanifest");
        let usual = third.join(USUAL_FOLDER);
        std::fs::create_dir_all(usual.join("Release")).expect("a game folder with no appmanifest");
        std::fs::write(usual.join("Release").join(GAME_EXE), b"").expect("a stand-in exe");

        let in_second = Game::find_in(&[first.clone(), second.clone(), third.clone()]);
        let in_third = Game::find_in(&[first.clone(), third]);
        // A leftover in the first library's usual folder, which Steam does not know.
        let leftover = first.join(USUAL_FOLDER).join("Release");
        let nowhere = Game::find_in(std::slice::from_ref(&first));
        std::fs::create_dir_all(&leftover).expect("a leftover game folder");
        std::fs::write(leftover.join(GAME_EXE), b"").expect("a stand-in exe");
        let past_leftover = Game::find_in(&[first, second]);
        let [renamed, usual] =
            [renamed, usual].map(|folder| pinned::final_path(&folder).expect("final"));
        assert_eq!(in_second.expect("found").folder(), renamed);
        assert_eq!(past_leftover.expect("found").folder(), renamed);
        assert_eq!(in_third.expect("found").folder(), usual);
        assert!(nowhere.is_err());
    }

    // A game moved out of its library with a junction: the setup works in the folder the junction leads to, but looks
    // for the Workshop item through the library's path, since Steam starts the game and keeps its items there.
    #[test]
    fn a_game_moved_with_a_junction_is_listed_under_its_library() {
        let root = TestFolder::new("junction");
        let moved = root.join("moved").join("Scrap Mechanic");
        std::fs::create_dir_all(moved.join("Release")).expect("the moved game folder");
        std::fs::write(moved.join("Release").join(GAME_EXE), b"").expect("a stand-in exe");
        let library = root.join("library");
        let junction = library.join(USUAL_FOLDER);
        std::fs::create_dir_all(junction.parent().expect("common")).expect("the library's common");
        let made = std::process::Command::new("cmd")
            .arg("/C")
            .arg("mklink")
            .arg("/J")
            .arg(&junction)
            .arg(&moved)
            .output()
            .expect("cmd runs");
        let folder = pinned::final_path(&moved).expect("final");

        let through = Game::at_in(&junction, &[]);
        let by_hand = Game::at_in(&moved, std::slice::from_ref(&library));
        let unknown = Game::at_in(&moved, &[]);
        assert!(made.status.success(), "{made:?}");
        let through = through.expect("the game through the junction");
        assert_eq!(through.folder(), folder);
        assert_eq!(through.listed_release(), junction.join("Release"));
        let by_hand = by_hand.expect("the game chosen where it lies");
        assert_eq!(by_hand.folder(), folder);
        assert_eq!(by_hand.listed_release(), junction.join("Release"));
        assert_eq!(
            unknown
                .expect("the game outside any library")
                .listed_release(),
            folder.join("Release")
        );
    }

    #[test]
    fn the_process_list_reads_and_an_exe_name_ends_at_its_terminator() {
        assert!(running().is_ok());
        let mut entry = [0u16; 260];
        for (slot, c) in entry.iter_mut().zip("xtask.exe".encode_utf16()) {
            *slot = c;
        }
        assert_eq!(exe_name(&entry), "xtask.exe");
    }
}
