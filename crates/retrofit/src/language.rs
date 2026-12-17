//! The language the game shows. The game keeps it in each player's `settings.json` as the name of one of its language
//! folders: "English", "German", "Russian" and so on (`Data/Gui/Language/languages.json` maps Steam's languages onto
//! them). Retrofit picks its own in-game texts by that name.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The language folder named in the settings the game saved last, if any.
pub fn saved() -> Option<String> {
    let users = Path::new(&std::env::var_os("APPDATA")?).join(r"Axolot Games\Scrap Mechanic\User");
    let settings = fs::read_to_string(newest_settings(&users)?).ok()?;
    language_in(&settings).map(str::to_owned)
}

/// The game's language folders in `Data/Gui/Language`, for the tests of the per-language texts.
#[cfg(test)]
pub const FOLDERS: [&str; 11] = [
    "Brazilian",
    "Chinese",
    "English",
    "French",
    "German",
    "Italian",
    "Japanese",
    "Korean",
    "Polish",
    "Russian",
    "Spanish",
];

/// `table`'s entry for `language`, a folder name as `saved` returns it.
pub fn pick<'a, T>(table: &'a [(&str, T)], language: Option<&str>) -> Option<&'a T> {
    (table.iter())
        .find(|(name, _)| Some(*name) == language)
        .map(|(_, entry)| entry)
}

// `%APPDATA%\Axolot Games\Scrap Mechanic\User\User_<steam id>\settings.json`, the newest of them: the player who
// played last, when several share the PC.
fn newest_settings(users: &Path) -> Option<PathBuf> {
    fs::read_dir(users)
        .ok()?
        .flatten()
        .filter(|user| {
            user.file_name()
                .to_str()
                .is_some_and(|name| name.starts_with("User_"))
        })
        .map(|user| user.path().join("settings.json"))
        .filter_map(|settings| Some((modified(&settings)?, settings)))
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, settings)| settings)
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
}

// The value of `"Language" : "<name>"`: the first `"Language"` followed by a colon, so a string value spelt the same
// way is skipped. The file is the game's own flat JSON, and a key spelt differently or a value containing an escape
// cannot name a language folder, so no real JSON parser is needed.
fn language_in(settings: &str) -> Option<&str> {
    const KEY: &str = "\"Language\"";
    settings.match_indices(KEY).find_map(|(at, _)| {
        let value = settings[at + KEY.len()..]
            .trim_start()
            .strip_prefix(':')?
            .trim_start()
            .strip_prefix('"')?;
        value
            .split_once('"')
            .map(|(name, _)| name)
            .filter(|name| !name.contains('\\'))
    })
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    #[test]
    fn the_language_is_read_as_the_game_writes_it() {
        let file =
            "{\n\t\"FieldOfView\" : 70,\n\t\"Language\" : \"Russian\",\n\t\"Gamma\" : 1.0\n}\n";
        assert_eq!(language_in(file), Some("Russian"));
        assert_eq!(language_in(r#"{"Language":"French"}"#), Some("French"));
        assert_eq!(language_in(r#"{"Language" : 3}"#), None);
        assert_eq!(language_in(r#"{"Language" : "Rus\"sian"}"#), None);
        assert_eq!(language_in(r#"{"LanguageX" : "French"}"#), None);
        assert_eq!(language_in(r#"{"Language" : "unterminated"#), None);
        assert_eq!(
            language_in(r#"{"Title" : "Language", "Language" : "German"}"#),
            Some("German"),
            "a value spelt as the key is passed over"
        );
        assert_eq!(language_in(""), None);
    }

    #[test]
    fn the_newest_users_settings_are_read_and_other_folders_are_not() {
        let users = TestFolder::new("language");
        let write = |folder: &str, language: &str| {
            let dir = users.join(folder);
            fs::create_dir_all(&dir).expect("a temp folder");
            let settings = dir.join("settings.json");
            fs::write(&settings, format!("{{\"Language\" : \"{language}\"}}")).expect("written");
            settings
        };
        let older = write("User_1", "German");
        let newer = write("User_2", "Polish");
        write("Backup", "French");
        let hour_ago = SystemTime::now() - std::time::Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(&older)
            .and_then(|file| file.set_modified(hour_ago))
            .expect("backdated");
        let found = newest_settings(&users);
        assert_eq!(found, Some(newer));
        assert_eq!(
            newest_settings(&users.join("gone")),
            None,
            "no folder, no settings"
        );
    }
}
