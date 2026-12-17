//! Paths in Retrofit's own folder, `DLLModules\Retrofit`, relative to `Release` as the record and the plan use them:
//! the settings, the log, slots.txt, the setup's record, and one folder per version holding its core and the files
//! the core leaves there.

use retrofit_update::layout;
use retrofit_update::version::Version;

pub const FOLDER: &str = r"DLLModules\Retrofit";
/// The player's settings.
pub const INI: &str = r"DLLModules\Retrofit\retrofit.ini";
/// A test build's notice, naming its recipient (`retrofit_update::test_build`).
pub const TEST_NOTICE: &str = r"DLLModules\Retrofit\README-TEST-BUILD.txt";
/// The licences of the code in Retrofit's files; [`LICENCES_FILE`] is the file's name inside Retrofit's folder.
pub const LICENCES: &str = r"DLLModules\Retrofit\THIRD_PARTY_NOTICES.txt";
pub const LICENCES_FILE: &str = "THIRD_PARTY_NOTICES.txt";
/// Which version runs ([`retrofit_update::slots`]), and the temporary file a write of it goes through.
pub const SLOTS: &str = r"DLLModules\Retrofit\slots.txt";
pub const SLOTS_TEMP: &str = r"DLLModules\Retrofit\slots.txt.new";
/// Files the core writes into the folder while the game runs. Uninstall removes them by name.
pub const FOLDER_MADE: [&str; 23] = [
    layout::INI_TEMP_FILE,
    layout::LOG_FILE,
    layout::PREVIOUS_LOG_FILE,
    layout::ACCESS_SEEN_FILE,
    layout::STEAM_BEHIND_FILE,
    layout::EDITOR_PLAY_ICON_FILE,
    layout::TILE_PLAY_WORLD_FILE,
    layout::OUTFIT_FRAME_FILES[0],
    layout::OUTFIT_FRAME_FILES[1],
    layout::OUTFIT_FRAME_FILES[2],
    layout::OUTFIT_FRAME_FILES[3],
    layout::CLOSED_ARROW_FILES[0],
    layout::CLOSED_ARROW_FILES[1],
    layout::CLOSED_ARROW_FILES[2],
    layout::CLOSED_ARROW_FILES[3],
    layout::SKINS_LOADING_FILE,
    layout::SKINS_LOADING_STAGED_FILE,
    layout::SKINS_QUARANTINE_FILE,
    layout::SKINS_QUARANTINE_STAGED_FILE,
    layout::WORN_SKINS_FILE,
    layout::WORN_SKINS_STAGED_FILE,
    layout::SPEED_UP_OFF_WORLDS_FILE,
    layout::SPEED_UP_OFF_WORLDS_STAGED_FILE,
];
/// The game's cache of the worlds it reads, kept beside them. For the tile's world in Retrofit's folder this is one
/// file in `Cache\Data` (`tile_play_<hash>.dco`) that every tile play rewrites. Uninstall removes that file, and the
/// two folders when nothing else is in them.
pub const GAME_CACHE: &str = "Cache";
/// The folder in [`GAME_CACHE`] that holds the file.
pub const GAME_CACHE_DATA: &str = "Data";
/// `file` in Retrofit's folder.
pub fn in_folder(file: &str) -> String {
    format!(r"{FOLDER}\{file}")
}

/// `DLLModules\Retrofit\Cache`.
pub fn game_cache_folder() -> String {
    in_folder(GAME_CACHE)
}

/// `DLLModules\Retrofit\Cache\Data`.
pub fn game_cache_data_folder() -> String {
    format!(r"{FOLDER}\{GAME_CACHE}\{GAME_CACHE_DATA}")
}

/// Whether `name`, in [`GAME_CACHE_DATA`], is the game's cache of the tile's world: `tile_play_`, hex digits, `.dco`.
pub fn is_game_cache_file(name: &str) -> bool {
    let stem = layout::TILE_PLAY_WORLD_FILE
        .strip_suffix(".world")
        .expect("the tile's world is a .world file");
    // Windows names match in any case.
    let name = name.to_ascii_lowercase();
    let Some(hash) = name
        .strip_suffix(".dco")
        .and_then(|base| base.strip_prefix(stem))
        .and_then(|rest| rest.strip_prefix('_'))
    else {
        return false;
    };
    !hash.is_empty() && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// `DLLModules\Retrofit\pictures`: the Workshop items' pictures the core keeps. Uninstall removes them
/// ([`layout::is_picture_file`]), and the folder when nothing else is in it.
pub fn pictures_folder() -> String {
    in_folder(layout::PICTURES_FOLDER)
}

/// `DLLModules\Retrofit\skin_rends`: the community skins' rends and icons the core writes. Uninstall removes them
/// ([`layout::skin_file_item`]), and the folder when nothing else is in it.
pub fn skin_rends_folder() -> String {
    in_folder(layout::SKIN_RENDS_FOLDER)
}

/// `DLLModules\Retrofit\<version>`.
pub fn version_folder(version: Version) -> String {
    format!(r"{FOLDER}\{version}")
}

/// `file` in the folder of `version`.
pub fn in_version(version: Version, file: &str) -> String {
    format!(r"{FOLDER}\{version}\{file}")
}

#[cfg(test)]
mod tests {
    use retrofit_update::slots;

    use super::*;
    use crate::record::{self, Name};

    #[test]
    fn the_names_agree_with_the_ones_the_loader_and_the_core_use() {
        let folder = format!(r"{}\{}", Name::Modules.relative(), layout::FOLDER);
        assert_eq!(FOLDER, folder);
        assert_eq!(INI, in_folder(layout::INI_FILE));
        assert_eq!(TEST_NOTICE, in_folder(retrofit_update::test_build::FILE));
        assert_eq!(LICENCES, in_folder(LICENCES_FILE));
        assert_eq!(SLOTS, in_folder(slots::FILE));
        assert_eq!(SLOTS_TEMP, in_folder(slots::TEMP_FILE));
        assert_eq!(record::FILE, in_folder(record::FILE_NAME));
        let version = "0.4.1".parse().expect("a version");
        assert_eq!(version_folder(version), r"DLLModules\Retrofit\0.4.1");
        assert_eq!(
            in_version(version, layout::CORE_FILE),
            r"DLLModules\Retrofit\0.4.1\retrofit_core.dll"
        );
    }

    #[test]
    fn the_game_cache_of_the_tiles_world_is_known_by_its_name_alone() {
        // A name the game gave it.
        assert!(is_game_cache_file("tile_play_6C5E69E273E63765.dco"));
        assert!(is_game_cache_file("TILE_PLAY_6c5e69e273e63765.DCO"));
        for other in [
            "tile_play_.dco",
            "tile_play_6C5E69E273E6376G.dco",
            "tile_play6C5E69E273E63765.dco",
            "tile_play_6C5E69E273E63765.dco.bak",
            "world_6C5E69E273E63765.dco",
            "tile_play.world",
            "тайл_play_6C.dco",
        ] {
            assert!(!is_game_cache_file(other), "{other}");
        }
    }
}
