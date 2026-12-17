//! Where Retrofit's files live, relative to the loader's folder (`Release\DLLModules`):
//!
//! ```text
//! DLLModules\retrofit.dll                         the loader
//! DLLModules\Retrofit\retrofit.ini, retrofit.log    the player's settings and the log
//! DLLModules\Retrofit\slots.txt                   which version runs
//! DLLModules\Retrofit\<version>\retrofit_core.dll  a version of the core
//! ```
//!
//! SM-DLL-Injector loads only the `*.dll` files directly in `DLLModules` and never descends into its subfolders, so
//! only the loader loads the cores, and the loader is the only Retrofit file in `DLLModules` itself.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;

use crate::version::Version;

// Long paths can exceed MAX_PATH; the buffer grows until the name fits, up to the longest Windows path.
const LONGEST_PATH: usize = 32_768;

/// The game's exe. The injector also loads into the other tools in `Release`; Retrofit stays out of those.
pub const GAME_EXE: &str = "ScrapMechanic.exe";
/// The folder next to the loader that holds the rest of Retrofit: the settings, the log, slots.txt and the core
/// versions.
pub const FOLDER: &str = "Retrofit";
/// The player's settings, in [`FOLDER`].
pub const INI_FILE: &str = "retrofit.ini";
/// The temporary file a settings write goes through; one found later is left over from an interrupted write.
pub const INI_TEMP_FILE: &str = "retrofit.ini.tmp";
/// The core inside each version folder.
pub const CORE_FILE: &str = "retrofit_core.dll";
/// The start count of a version on trial, kept in its folder until the game has shown the main menu or a world with it
/// ([`crate::trial`]).
pub const STARTING_FILE: &str = "retrofit.starting";
/// Left in a version's folder by a fault in that version's own code, by the loader when the version was rolled back
/// for another reason, or by the updater when a newer version arrived before the trial ended.
pub const CRASH_MARKER_FILE: &str = "retrofit.crash";
/// Holds a main menu notice's text, and its question if it asks one. Written to the version's folder just before the
/// notice is shown and deleted once the player answers. One found at startup belongs to a notice that never got an
/// answer (the game crashed or closed while it was up), so that version shows it again first.
pub const NOTICE_FILE: &str = "retrofit.notice";
/// The newer version that the core has already told the player needs a new setup, so the player hears it only once
/// per version.
pub const TOLD_FILE: &str = "retrofit.told";
/// Written at every start by test builds before the first release. Nothing reads it; it is only cleaned up.
const CONFIRMED_FILE: &str = "confirmed";
/// Files a version leaves in its folder by running, besides the core. They are deleted before the version is installed
/// there again, and along with the folder.
pub const RUN_FILES: [&str; 5] = [
    STARTING_FILE,
    CRASH_MARKER_FILE,
    NOTICE_FILE,
    TOLD_FILE,
    CONFIRMED_FILE,
];
/// In [`FOLDER`]: the `issued` time of the newest access list a test build has accepted, so an older list is refused
/// ([`crate::access`]).
pub const ACCESS_SEEN_FILE: &str = "retrofit-access.seen";
/// In [`FOLDER`], while Steam's copy of the Workshop item is older than the item's published version: when the core
/// first noticed, in Unix seconds, so the wait is measured across starts.
pub const STEAM_BEHIND_FILE: &str = "retrofit.steam-behind";
/// The current session's log in [`FOLDER`], and the previous session's.
pub const LOG_FILE: &str = "retrofit.log";
pub const PREVIOUS_LOG_FILE: &str = "retrofit.prev.log";
/// In [`FOLDER`]: the world editor's Play button icon, written by the core for the game to load.
pub const EDITOR_PLAY_ICON_FILE: &str = "editor_play.png";
/// In [`FOLDER`]: the world the Tile Builder's Play button starts a tile in, written by the core for the game to load.
pub const TILE_PLAY_WORLD_FILE: &str = "tile_play.world";
/// In [`FOLDER`]: the blue frame on a worn outfit piece's tile, one per resolution the game uses, written by the core
/// for the game to load.
pub const OUTFIT_FRAME_FILES: [&str; 4] = [
    "outfit_frame_72.png",
    "outfit_frame_108.png",
    "outfit_frame_144.png",
    "outfit_frame_216.png",
];
/// In [`FOLDER`]: the grey arrow box of a dropdown a joining client cannot change, one per resolution the game uses,
/// written by the core for the game to load.
pub const CLOSED_ARROW_FILES: [&str; 4] = [
    "closed_arrow_60.png",
    "closed_arrow_90.png",
    "closed_arrow_120.png",
    "closed_arrow_180.png",
];
/// In [`FOLDER`]: the community skins the game is loading a piece of right now, and the skins it closed while loading
/// (`retrofit_skins::quarantine`). Each file is written through the staged copy next to it.
pub const SKINS_LOADING_FILE: &str = "skins-loading.txt";
pub const SKINS_LOADING_STAGED_FILE: &str = "skins-loading.txt.new";
pub const SKINS_QUARANTINE_FILE: &str = "skins-quarantine.txt";
pub const SKINS_QUARANTINE_STAGED_FILE: &str = "skins-quarantine.txt.new";
/// In [`FOLDER`]: save paths, one per line, of the worlds where the player left the Gameplay page's speed-up row off.
/// Written through the staged copy next to it.
pub const SPEED_UP_OFF_WORLDS_FILE: &str = "speed-up-off-worlds.txt";
pub const SPEED_UP_OFF_WORLDS_STAGED_FILE: &str = "speed-up-off-worlds.txt.new";
/// In [`FOLDER`]: what the player's character wears, while that is more skins than the game's character file has room
/// for. Written through the staged copy next to it.
pub const WORN_SKINS_FILE: &str = "worn-skins.txt";
pub const WORN_SKINS_STAGED_FILE: &str = "worn-skins.txt.new";
/// In [`FOLDER`]: Workshop item pictures, written by the core for the game to load ([`is_picture_file`]).
pub const PICTURES_FOLDER: &str = "pictures";
/// Takes the place of `.png` on a picture's temporary file while it is being written.
pub const PICTURE_PART_SUFFIX: &str = ".part";
const PICTURE_HASH_LEN: usize = 40;
/// In [`FOLDER`]: community skin rends and icons, written by the core for the game to load ([`skin_rend_file`],
/// [`skin_icon_file`]).
pub const SKIN_RENDS_FOLDER: &str = "skin_rends";
/// Read limit for a core file. The core is about 3 MiB, so anything near this size is not a core.
pub const MOST_CORE_BYTES: u64 = 16 << 20;
/// Appended to a file's name while it is written, until it is flushed and renamed into place. One found later is left
/// over from an interrupted write, and the setup deletes it.
pub const WRITING_SUFFIX: &str = ".retrofit-new";

/// The file `module` was loaded from; a null module means the process's exe.
#[allow(
    clippy::not_unsafe_ptr_arg_deref,
    reason = "a module handle is looked up in the system loader's list, never read through; an unknown one fails the call"
)]
pub fn module_file(module: HMODULE) -> Option<PathBuf> {
    let mut buffer = vec![0u16; 260];
    loop {
        let capacity = u32::try_from(buffer.len()).ok()?;
        // SAFETY: the buffer holds `capacity` u16s, and GetModuleFileNameW writes at most that many.
        let written = unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), capacity) } as usize;
        if written == 0 {
            return None;
        }
        if written < buffer.len() {
            buffer.truncate(written);
            return Some(PathBuf::from(OsString::from_wide(&buffer)));
        }
        if buffer.len() >= LONGEST_PATH {
            return None;
        }
        buffer.resize(buffer.len() * 2, 0);
    }
}

pub fn is_game_exe(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(GAME_EXE))
}

/// `DLLModules\Retrofit`.
pub fn folder(modules_dir: &Path) -> PathBuf {
    modules_dir.join(FOLDER)
}

/// `DLLModules\Retrofit\<version>`.
pub fn version_dir(modules_dir: &Path, version: Version) -> PathBuf {
    folder(modules_dir).join(version.to_string())
}

/// The version a version folder is named for, or `None` when the name is not a version.
pub fn version_of(version_dir: &Path) -> Option<Version> {
    version_dir.file_name()?.to_str()?.parse().ok()
}

/// `DLLModules\Retrofit\<version>\retrofit_core.dll`.
pub fn core_path(modules_dir: &Path, version: Version) -> PathBuf {
    version_dir(modules_dir, version).join(CORE_FILE)
}

/// The settings Retrofit reads: `DLLModules\Retrofit\retrofit.ini`.
pub fn ini_path(modules_dir: &Path) -> PathBuf {
    folder(modules_dir).join(INI_FILE)
}

/// Whether `name` in [`PICTURES_FOLDER`] is one of the core's pictures or its temporary file: the image's SHA-1 in hex,
/// an optional `_<width>x<height>`, then `.png` or [`PICTURE_PART_SUFFIX`].
pub fn is_picture_file(name: &str) -> bool {
    // Windows file names are case-insensitive.
    let name = name.to_ascii_lowercase();
    let Some(stem) = name
        .strip_suffix(".png")
        .or_else(|| name.strip_suffix(PICTURE_PART_SUFFIX))
    else {
        return false;
    };
    let Some((hash, size)) = stem.split_at_checked(PICTURE_HASH_LEN) else {
        return false;
    };
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        && (size.is_empty()
            || size
                .strip_prefix('_')
                .and_then(|size| size.split_once('x'))
                .is_some_and(|(width, height)| digits(width) && digits(height)))
}

/// The rend file in [`SKIN_RENDS_FOLDER`] for the piece at `place` of Workshop item `item`; `gender` is `f` or `m`.
pub fn skin_rend_file(item: u64, place: u8, gender: char) -> String {
    format!("{item}_{place}_{gender}.rend")
}

/// The icon file in [`SKIN_RENDS_FOLDER`] for the piece at `place` of Workshop item `item`.
pub fn skin_icon_file(item: u64, place: u8) -> String {
    format!("{item}_{place}.png")
}

/// The Workshop item a rend or icon file `name` in [`SKIN_RENDS_FOLDER`] belongs to, or `None` for any other name.
pub fn skin_file_item(name: &str) -> Option<u64> {
    // Windows file names are case-insensitive.
    let name = name.to_ascii_lowercase();
    let mut parts = name.split(['_', '.']);
    let item = parts.next()?.parse().ok()?;
    let place = parts.next()?.parse().ok()?;
    let is_rend = |gender| name == skin_rend_file(item, place, gender);
    (is_rend('f') || is_rend('m') || name == skin_icon_file(item, place)).then_some(item)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_known_by_its_name_alone() {
        let hash = "0b984e8aed388e7132fc41504d84da9f13972f97";
        for ours in [
            format!("{hash}_280x160.png"),
            format!("{hash}_840x680.part"),
            format!("{hash}.part"),
            format!("{}_280X160.PNG", hash.to_ascii_uppercase()),
        ] {
            assert!(is_picture_file(&ours), "{ours}");
        }
        for other in [
            "preview.png".to_owned(),
            hash.to_owned(),
            format!("{hash}_280x160.jpg"),
            format!("{hash}_280x.png"),
            format!("{hash}_x160.png"),
            format!("{hash}280x160.png"),
            format!("{}_280x160.png", &hash[1..]),
            format!("g{}_280x160.png", &hash[1..]),
            format!("{}\u{439}.png", &hash[1..]),
        ] {
            assert!(!is_picture_file(&other), "{other}");
        }
    }

    #[test]
    fn a_skins_rend_or_icon_is_known_by_its_name_alone() {
        assert_eq!(skin_rend_file(42, 3, 'm'), "42_3_m.rend");
        assert_eq!(skin_icon_file(42, 3), "42_3.png");
        for name in ["42_3_f.rend", "42_15_M.REND", "42_3.png", "42_15.PNG"] {
            assert_eq!(skin_file_item(name), Some(42), "{name}");
        }
        for other in [
            "42.rend",
            "42_3.rend",
            "42_3_x.rend",
            "42_3_f_1.rend",
            "042_3_f.rend",
            "+42_3_f.rend",
            "42_256_f.rend",
            "hat_3_f.rend",
            "42_3_f.png",
            "42.png",
            "042_3.png",
            "42_256.png",
            "42_3.png.bak",
            "",
        ] {
            assert_eq!(skin_file_item(other), None, "{other}");
        }
    }

    #[test]
    fn a_versions_core_sits_in_its_own_folder_under_retrofit() {
        let modules = Path::new(r"C:\Steam\Scrap Mechanic\Release\DLLModules");
        let version = "0.4.1".parse().expect("a version");
        assert_eq!(
            core_path(modules, version),
            Path::new(
                r"C:\Steam\Scrap Mechanic\Release\DLLModules\Retrofit\0.4.1\retrofit_core.dll"
            )
        );
    }

    #[test]
    fn the_exe_has_a_file() {
        let exe = module_file(std::ptr::null_mut()).expect("the test binary has a path");
        assert!(exe.is_file(), "{}", exe.display());
    }

    #[test]
    fn only_the_games_exe_is_the_game() {
        assert!(is_game_exe(Path::new(r"D:\SM\Release\ScrapMechanic.exe")));
        assert!(is_game_exe(Path::new(r"D:\SM\Release\scrapmechanic.EXE")));
        assert!(!is_game_exe(Path::new(r"D:\SM\Release\ModTool.exe")));
        assert!(!is_game_exe(Path::new(
            r"D:\SM\Release\ScrapMechanic.exe.bak"
        )));
        assert!(!is_game_exe(Path::new(r"D:\ScrapMechanic.exe\other.exe")));
    }
}
