//! Blue copies of the game's tile atlases, which frame a worn piece's tile (`layers`). They are built into the DLL and
//! written into Retrofit's folder at process attach; the game knows that folder by a key of its own (`RETROFIT_KEY`).

use std::fs;
use std::path::Path;

use retrofit_update::layout;

use super::table::Content;
use crate::hooks::content_folder;

/// Each blue atlas: the height of the game atlas it stands in for (`Gui/Resolutions/*/Inventory/
/// gui_inventory_bg_default.png`, twice as wide as high: the normal state, then the selected one), its file name and
/// its bytes.
pub const ATLASES: [(i32, &str, &[u8]); 4] = [
    (
        72,
        layout::OUTFIT_FRAME_FILES[0],
        include_bytes!("frames/item_background_blue_72.png"),
    ),
    (
        108,
        layout::OUTFIT_FRAME_FILES[1],
        include_bytes!("frames/item_background_blue_108.png"),
    ),
    (
        144,
        layout::OUTFIT_FRAME_FILES[2],
        include_bytes!("frames/item_background_blue_144.png"),
    ),
    (
        216,
        layout::OUTFIT_FRAME_FILES[3],
        include_bytes!("frames/item_background_blue_216.png"),
    ),
];

/// `folder` (`DLLModules\Retrofit`) as the game will know it.
pub fn content(folder: &Path) -> Result<Content, String> {
    Ok(Content {
        key: content_folder::RETROFIT_KEY.to_owned(),
        folder: content_folder::game_path(folder)?,
    })
}

/// Writes each atlas into `folder` (`DLLModules\Retrofit`) unless it is already there. Returns the reason when it
/// cannot.
pub fn write(folder: &Path) -> Result<(), String> {
    for (_, file, bytes) in ATLASES {
        let path = folder.join(file);
        if fs::read(&path).ok().as_deref() != Some(bytes) {
            fs::write(&path, bytes)
                .map_err(|error| format!("{} could not be written: {error}", path.display()))?;
        }
    }
    Ok(())
}

/// `file` as the game reads it, `$CONTENT_<key>/<file>`.
pub fn path(file: &str) -> String {
    format!("$CONTENT_{}/{file}", content_folder::RETROFIT_KEY)
}

#[cfg(test)]
mod tests {
    use std::fs::{File, FileTimes};
    use std::time::{Duration, SystemTime};

    use retrofit_testfolder::TestFolder;

    use super::*;

    #[test]
    fn each_atlas_is_written_once_and_a_changed_one_again() {
        let folder = TestFolder::new("frames");
        let (_, file, bytes) = ATLASES[1];
        fs::write(folder.join(file), b"stale").expect("written");
        let (_, kept, kept_bytes) = ATLASES[0];
        let kept = folder.join(kept);
        fs::write(&kept, kept_bytes).expect("written");
        let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        (File::options().write(true).open(&kept))
            .and_then(|file| file.set_times(FileTimes::new().set_modified(old)))
            .expect("an old time");
        let written = write(&folder);
        let content = content(&folder).expect("a Unicode path");
        let read: Vec<Vec<u8>> = (ATLASES.iter())
            .map(|(_, file, _)| fs::read(folder.join(file)).expect("written"))
            .collect();
        let kept_time = fs::metadata(&kept).and_then(|metadata| metadata.modified());
        assert_eq!(
            kept_time.expect("its time"),
            old,
            "an atlas already there is not written again"
        );
        written.expect("a writable folder");
        assert_eq!(content.key, content_folder::RETROFIT_KEY);
        assert!(!content.folder.contains('\\'), "{}", content.folder);
        assert_eq!(read[1], bytes);
        for ((_, _, bytes), read) in ATLASES.iter().zip(&read) {
            assert_eq!(read.as_slice(), *bytes);
        }
    }

    #[test]
    fn a_folder_that_cannot_be_written_says_which_file() {
        let folder = TestFolder::new("frames-missing");
        let why = write(&folder.join("gone")).expect_err("no such folder");
        assert!(why.contains(ATLASES[0].1), "{why}");
    }

    #[test]
    fn each_atlas_is_a_png_twice_as_wide_as_its_height() {
        for (height, _, bytes) in ATLASES {
            assert_eq!(&bytes[1..4], b"PNG");
            let word =
                |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().expect("4 bytes"));
            assert_eq!((word(16), word(20)), (2 * height as u32, height as u32));
        }
    }

    #[test]
    fn an_atlas_is_read_through_the_key() {
        assert_eq!(
            path("outfit_frame_72.png"),
            "$CONTENT_5be7e26d-036f-4476-94f7-fce2fd86a3fa/outfit_frame_72.png"
        );
    }
}
