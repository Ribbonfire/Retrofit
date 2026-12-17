//! Checks the editors' saves on disk. Neither editor's save reports whether the write succeeded (a full disk, a locked
//! file), and Play leaves the editor for the game, so anything not written would be lost. We check the player's files
//! instead.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The kinds of content the editors write, each with its folder under every player's folder.
#[derive(Clone, Copy)]
pub enum Kind {
    Tiles,
    Worlds,
}

impl Kind {
    fn folder(self) -> &'static str {
        match self {
            Self::Tiles => "Tiles",
            Self::Worlds => "Worlds",
        }
    }
}

/// The game's folder for players' own content: one `User_<steam id>` folder per player, each with `Tiles` and
/// `Worlds`.
pub fn users_folder() -> Option<PathBuf> {
    let app_data = std::env::var_os("APPDATA")?;
    Some(
        Path::new(&app_data)
            .join("Axolot Games")
            .join("Scrap Mechanic")
            .join("User"),
    )
}

// Whether a path component from the game stays inside its parent: no separator, no drive or stream colon, no `.` or
// `..`.
fn plain(part: &str) -> bool {
    !part.is_empty() && part != "." && part != ".." && !part.contains(['/', '\\', ':'])
}

/// The paths of every player's copy of `name` in the content folder `$CONTENT_<id>`, whether or not the file exists:
/// one for each `<users>\User_*\<kind>\<id>` folder that does. Empty for any other folder, or for an id or name that
/// would escape it.
pub fn copies(users: &Path, kind: Kind, folder: &str, name: &str) -> Vec<PathBuf> {
    let Some(id) = folder.strip_prefix("$CONTENT_").filter(|id| plain(id)) else {
        return Vec::new();
    };
    let Ok(players) = fs::read_dir(users) else {
        return Vec::new();
    };
    if !plain(name) {
        return Vec::new();
    }
    players
        .flatten()
        .map(|player| player.path().join(kind.folder()).join(id))
        .filter(|content| content.is_dir())
        .map(|content| content.join(name))
        .collect()
}

/// When each of `files` was last written, taken before a save that writes one of them.
pub struct Before {
    files: Vec<PathBuf>,
    times: Vec<Option<SystemTime>>,
}

fn times(files: &[PathBuf]) -> Vec<Option<SystemTime>> {
    files
        .iter()
        .map(|file| fs::metadata(file).and_then(|meta| meta.modified()).ok())
        .collect()
}

impl Before {
    pub fn of(files: Vec<PathBuf>) -> Self {
        Self {
            times: times(&files),
            files,
        }
    }

    /// Called after the save. If none of the files was written whole, returns the one it should have written.
    pub fn unwritten(&self) -> Option<PathBuf> {
        let after = times(&self.files);
        let took = self
            .times
            .iter()
            .zip(&after)
            .zip(&self.files)
            .any(|((&before, &after), file)| written(before, after) && whole(file));
        if took {
            return None;
        }
        let there = self.files.iter().zip(&after);
        there
            .filter_map(|(file, after)| after.and(Some(file)))
            .chain(&self.files)
            .next()
            .cloned()
    }
}

/// Whether the save changed or created the file. Any change of time counts, not only a later one: a file stamped ahead
/// of the clock (copied from another PC, or the clock set back) gets an earlier time when written.
fn written(before: Option<SystemTime>, after: Option<SystemTime>) -> bool {
    after.is_some() && after != before
}

/// Whether the file holds a complete save. The game truncates a file when it opens it for writing (std::ofstream), so
/// a full disk leaves it empty or cut short. A world is one JSON object and must end in `}`; a cut in a non-empty tile
/// cannot be detected.
fn whole(file: &Path) -> bool {
    let last = || -> io::Result<u8> {
        let mut file = File::open(file)?;
        let mut last = [0];
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
        Ok(last[0])
    };
    let world = file
        .extension()
        .is_some_and(|extension| extension == "world");
    // A file that cannot be read back (a virus scanner has it open) still counts as written if it is not empty.
    match last() {
        Ok(last) => !world || last == b'}',
        Err(_) => fs::metadata(file).is_ok_and(|meta| meta.len() > 0),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use retrofit_testfolder::TestFolder;

    use super::*;

    const ID: &str = "c7da8a36-d748-4532-86bb-8766f2bfcb2b";

    // A stand-in for the game's User folder: three players, the first with no content, the other two with the tile
    // folder. Removed when dropped.
    struct Users(TestFolder);

    impl Users {
        fn new(name: &str) -> Self {
            let users = TestFolder::new(name);
            fs::create_dir_all(users.join("User_1")).expect("a player");
            for player in ["User_2", "User_3"] {
                fs::create_dir_all(users.join(player).join("Tiles").join(ID)).expect("a folder");
            }
            Self(users)
        }

        fn tile(&self, player: &str) -> PathBuf {
            self.0.join(player).join("Tiles").join(ID).join("road.tile")
        }

        // The same path, written with the modification time `at`.
        fn tile_of(&self, player: &str, at: SystemTime) -> PathBuf {
            let file = self.tile(player);
            fs::write(&file, b"old").expect("the tile");
            fs::File::options()
                .write(true)
                .open(&file)
                .expect("the file")
                .set_modified(at)
                .expect("stamped");
            file
        }
    }

    fn long_ago() -> SystemTime {
        SystemTime::now() - Duration::from_secs(3600)
    }

    #[test]
    fn every_players_copy_is_found_under_its_kind() {
        let users = Users::new("found");
        let folder = format!("$CONTENT_{ID}");
        let mut tiles = copies(&users.0, Kind::Tiles, &folder, "road.tile");
        tiles.sort();
        assert_eq!(tiles, [users.tile("User_2"), users.tile("User_3")]);
        assert!(copies(&users.0, Kind::Worlds, &folder, "road.tile").is_empty());
        let worlds = users.0.join("User_1").join("Worlds").join(ID);
        fs::create_dir_all(&worlds).expect("a world folder");
        assert_eq!(
            copies(&users.0, Kind::Worlds, &folder, "a.world"),
            [worlds.join("a.world")]
        );
    }

    #[test]
    fn a_folder_of_no_player_and_a_part_leaving_the_content_find_nothing() {
        let users = Users::new("refused");
        for folder in [
            "$GAME_DATA/Terrain".to_owned(),
            format!("$MOD_DATA_{ID}"),
            "$CONTENT_0b5ea6b8-0000-0000-0000-000000000000".to_owned(),
            "$CONTENT_".to_owned(),
            "$CONTENT_.".to_owned(),
            "$CONTENT_..".to_owned(),
            format!("$CONTENT_{ID}/.."),
            format!(r"$CONTENT_..\{ID}"),
            format!("$CONTENT_C:{ID}"),
        ] {
            let found = copies(&users.0, Kind::Tiles, &folder, "road.tile");
            assert!(found.is_empty(), "{folder}: {found:?}");
        }
        for name in ["", "..", "a/b.tile", r"..\b.tile", "a.tile:stream"] {
            let found = copies(&users.0, Kind::Tiles, &format!("$CONTENT_{ID}"), name);
            assert!(found.is_empty(), "{name}: {found:?}");
        }
        let nowhere = users.0.join("no such folder");
        assert!(copies(&nowhere, Kind::Tiles, &format!("$CONTENT_{ID}"), "a.tile").is_empty());
    }

    #[test]
    fn a_save_into_any_copy_took() {
        let users = Users::new("took");
        let files = ["User_2", "User_3"].map(|player| users.tile_of(player, long_ago()));
        let before = Before::of(files.to_vec());
        assert_eq!(before.unwritten(), Some(files[0].clone()));
        fs::write(&files[1], b"new").expect("the save");
        assert_eq!(before.unwritten(), None);
    }

    #[test]
    fn a_file_the_save_makes_took_and_one_not_made_is_named() {
        let users = Users::new("made");
        let files = [users.tile("User_2")];
        let before = Before::of(files.to_vec());
        assert_eq!(before.unwritten(), Some(files[0].clone()));
        fs::write(&files[0], b"new").expect("the save");
        assert_eq!(before.unwritten(), None);
    }

    #[test]
    fn the_copy_there_is_the_one_named() {
        let users = Users::new("named");
        let files = [users.tile("User_2"), users.tile_of("User_3", long_ago())];
        assert_eq!(
            Before::of(files.to_vec()).unwritten(),
            Some(files[1].clone())
        );
    }

    #[test]
    fn a_file_stamped_ahead_of_the_clock_is_still_seen_written() {
        let users = Users::new("ahead");
        let ahead = SystemTime::now() + Duration::from_secs(86_400);
        let files = [users.tile_of("User_2", ahead)];
        let before = Before::of(files.to_vec());
        fs::write(&files[0], b"new").expect("the save");
        assert_eq!(before.unwritten(), None);
    }

    // The game truncates the file when it opens it, and a full disk accepts nothing more.
    #[test]
    fn a_file_the_save_emptied_or_cut_is_no_write() {
        let users = TestFolder::new("cut");
        for (name, cut, whole) in [
            ("a.tile", "", "TILE"),
            ("a.world", "", "{}"),
            ("b.world", r#"{"cellData" : ["#, r#"{"cellData" : []}"#),
        ] {
            let file = users.join(name);
            let before = Before::of(vec![file.clone()]);
            fs::write(&file, cut).expect("the cut save");
            assert_eq!(before.unwritten(), Some(file.clone()), "{name}");
            fs::write(&file, whole).expect("the save");
            assert_eq!(before.unwritten(), None, "{name}");
        }
    }

    #[test]
    fn a_file_gone_is_no_write() {
        let users = Users::new("gone");
        let files = [users.tile_of("User_2", long_ago())];
        let before = Before::of(files.to_vec());
        fs::remove_file(&files[0]).expect("removed");
        assert_eq!(before.unwritten(), Some(files[0].clone()));
    }
}
