//! A skin's files as the game will read them. A rend names its files under `$CONTENT_<localId>`, and a localId is the
//! author's own text: an item could copy a mod's or another skin's, and the game keeps the first folder registered under
//! a key. So the game knows a skin's folder by a key made from its Workshop id, and reads each rend from a copy in
//! `DLLModules\Retrofit\skin_rends` written with that key in the localId's place. The meshes and textures stay in the
//! item.
//!
//! The icons are copied there too. MyGUI takes a file only by the first key its folder was registered under, and the
//! game registers a Workshop item's folder under the localId before Retrofit does, so icons read from the item's own
//! folder leave every tile blank.

use std::fs;
use std::io;
use std::path::Path;

use retrofit_skins::files::Skin;
use retrofit_skins::quarantine::Entry;
use retrofit_skins::uuid;
use retrofit_update::layout;

use super::outfit;
use super::table::{Content, Piece, Tag};
use super::{frames, guard::Guarded};
use crate::hooks::content_folder;

/// A skin with its rends written where the game reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub item: u64,
    pub content: Content,
    pub pieces: Vec<Piece>,
    pub guarded: Guarded,
}

/// The folder `folder` of skin item `item` as the game will know it.
pub fn content(item: u64, folder: &Path) -> Result<Content, String> {
    Ok(Content {
        key: uuid::text(&uuid::folder_uuid(item)),
        folder: content_folder::game_path(folder)?,
    })
}

/// Writes `skin`'s rends and icons into `folder` (`DLLModules\Retrofit`) and returns its pieces. `seen` marks a skin
/// that is here only because another player wears it.
pub fn make(skin: &Skin, folder: &Path, seen: bool) -> Result<Made, String> {
    let content = content(skin.item, &skin.folder)?;
    let rends = folder.join(layout::SKIN_RENDS_FOLDER);
    fs::create_dir_all(&rends)
        .map_err(|error| format!("{} could not be made: {error}", rends.display()))?;
    let write = |name: String, bytes: Vec<u8>| -> Result<String, String> {
        let file = rends.join(&name);
        if fs::read(&file).ok().as_ref() != Some(&bytes) {
            fs::write(&file, &bytes)
                .map_err(|error| format!("{} could not be written: {error}", file.display()))?;
        }
        Ok(format!("{}{name}", rend_prefix()))
    };
    let is_outfit = skin.item == outfit::ITEM;
    let pieces = (skin.pieces.iter())
        .map(|piece| {
            let write_rend = |rend, gender| {
                let name = layout::skin_rend_file(skin.item, piece.place, gender);
                write(name, skin.rend_under(rend, &content.key)?)
            };
            Ok(Piece {
                uuid: piece.uuid,
                item: skin.item,
                category: piece.slot.category(),
                name: piece.name.clone(),
                names: piece.names.clone(),
                female: write_rend(&piece.female, 'f')?,
                male: (piece.male.as_ref())
                    .map(|male| write_rend(male, 'm'))
                    .transpose()?,
                icon: write(
                    layout::skin_icon_file(skin.item, piece.place),
                    skin.icon(&piece.icon)?,
                )?,
                template: piece.template.clone(),
                tag: match outfit::tag(piece.place) {
                    Some(number) if is_outfit => Tag::Outfit(number),
                    _ => Tag::Skin {
                        item: skin.item,
                        place: piece.place,
                    },
                },
                seen,
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(Made {
        item: skin.item,
        guarded: Guarded::new(skin.item, &Entry::of(skin)),
        content,
        pieces,
    })
}

/// The start of every skin rend's path, as the game reads it.
pub fn rend_prefix() -> String {
    frames::path(&format!("{}/", layout::SKIN_RENDS_FOLDER))
}

/// Deletes the rends and icons in `folder` (`DLLModules\Retrofit`) of items other than `items`: ones the player left,
/// and ones seen on another player in an earlier game.
pub fn forget_others(folder: &Path, items: &[u64]) -> io::Result<()> {
    let entries = match fs::read_dir(folder.join(layout::SKIN_RENDS_FOLDER)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        let item = entry.file_name().to_str().and_then(layout::skin_file_item);
        if item.is_some_and(|item| !items.contains(&item)) {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use retrofit_skins::files::{self, read_skin};
    use retrofit_testfolder::TestFolder;

    use super::*;

    /// A folder of the test's own, removed with it.
    pub struct Folder(pub TestFolder);

    impl Folder {
        pub fn new(name: &str) -> Self {
            let folder = TestFolder::new(name);
            Self(folder)
        }
    }

    /// The test skin in `retrofit_skins/fixtures`, read as item `item`.
    pub fn example(item: u64) -> files::Skin {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../retrofit_skins/fixtures/skin");
        read_skin(item, &folder)
            .expect("a skin")
            .expect("one Retrofit loads")
    }

    #[test]
    fn a_skins_rends_are_copied_under_its_items_key_and_its_icon_as_it_is() {
        let folder = Folder::new("made");
        let skin = example(42);
        let made = make(&skin, &folder.0, false).expect("made");
        let key = uuid::text(&uuid::folder_uuid(42));
        assert_eq!(made.content.key, key);
        assert!(
            !made.content.folder.contains('\\'),
            "{}",
            made.content.folder
        );
        let piece = &made.pieces[0];
        assert_eq!(
            piece.female,
            format!(
                "$CONTENT_{}/skin_rends/42_0_f.rend",
                content_folder::RETROFIT_KEY
            )
        );
        assert_eq!(
            piece.icon,
            format!(
                "$CONTENT_{}/skin_rends/42_0.png",
                content_folder::RETROFIT_KEY
            )
        );
        assert_eq!(
            fs::read(folder.0.join("skin_rends/42_0.png")).expect("a copy"),
            fs::read(skin.folder.join(skin.pieces[0].icon.as_str())).expect("the item's")
        );
        assert_eq!((piece.item, piece.seen), (42, false));
        assert_eq!(piece.tag, Tag::Skin { item: 42, place: 0 });
        let copy = fs::read_to_string(folder.0.join("skin_rends/42_0_f.rend")).expect("a copy");
        assert!(copy.contains(&format!("$CONTENT_{key}/")), "{copy}");
        assert!(!copy.contains(&skin.local_id), "{copy}");
        assert!(make(&skin, &folder.0, true).expect("made").pieces[0].seen);
    }

    #[test]
    fn a_rend_gone_since_the_skin_was_read_refuses_the_skin() {
        let folder = Folder::new("gone");
        let mut skin = example(42);
        skin.folder = folder.0.join("nowhere");
        let why = make(&skin, &folder.0, false).expect_err("no rend");
        assert!(why.starts_with(skin.pieces[0].female.as_str()), "{why}");
    }

    #[test]
    fn the_files_of_items_no_longer_here_go_and_other_files_stay() {
        let folder = Folder::new("forget");
        forget_others(&folder.0, &[]).expect("no folder yet");
        let rends = folder.0.join(layout::SKIN_RENDS_FOLDER);
        fs::create_dir_all(&rends).expect("the folder");
        for file in [
            "7_0.png",
            "7_0_f.rend",
            "8_0.png",
            "8_0_f.rend",
            "8_1_m.rend",
            "notes.txt",
        ] {
            fs::write(rends.join(file), "").expect("written");
        }
        forget_others(&folder.0, &[7]).expect("deleted");
        let mut left: Vec<_> = (fs::read_dir(&rends).expect("the folder"))
            .map(|entry| entry.expect("an entry").file_name())
            .collect();
        left.sort();
        assert_eq!(left, ["7_0.png", "7_0_f.rend", "notes.txt"]);
    }
}
