//! The Play button's icon, drawn to match the toolbar's set: a thin white outline that the toolbar tints, as it tints
//! Undo, Redo, Share and Exit (`ed_icon_*.png`, 64 px). The game's own `ed_icon_play.png` is the Tile Editor's boxed
//! glyph, unlike every other button on this toolbar. The PNG is compiled in and written next to the settings.
//!
//! The game loads it through Retrofit's folder variable (`content_folder`), which the first toolbar build registers
//! unless the outfit pieces already did so at game start.

use std::ffi::{CStr, CString};
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use crate::game::build::IconFolderSites;
use crate::hooks::content_folder::{self, ContentFolders, RETROFIT_VARIABLE};
use crate::log;
use retrofit_update::layout;

/// The icon; its stroke width and size match Undo's and Exit's.
const PNG: &[u8] = include_bytes!("play.png");
const FILE_NAME: &str = layout::EDITOR_PLAY_ICON_FILE;
/// Our icon's path through `RETROFIT_VARIABLE`.
const OURS: &CStr = c"$CONTENT_5be7e26d-036f-4476-94f7-fce2fd86a3fa/editor_play.png";
/// The game's own play icon, used when ours is unavailable.
const GAME_ICON: &CStr = c"$GAME_DATA/Gui/Editor/ed_icon_play.png";

/// Set at the first toolbar build that has a DirectoryManager; from then on the game knows Retrofit's folder.
static REGISTERED: OnceLock<()> = OnceLock::new();

/// Whether an earlier toolbar build registered Retrofit's folder as `RETROFIT_VARIABLE`.
pub(super) fn folder_taken() -> bool {
    REGISTERED.get().is_some()
}

/// Writes the icon into `folder` (`DLLModules\Retrofit`) unless it is already there, and returns the folder as the
/// game should read it (forward slashes), or the reason it could not.
pub fn write(folder: &Path) -> Result<CString, String> {
    let path = folder.join(FILE_NAME);
    if fs::read(&path).ok().as_deref() != Some(PNG) {
        fs::write(&path, PNG)
            .map_err(|error| format!("{} could not be written: {error}", path.display()))?;
    }
    CString::new(content_folder::game_path(folder)?)
        .map_err(|_| format!("{} holds a NUL", folder.display()))
}

/// Where the toolbar gets the icon from.
pub(super) enum Icon {
    Game,
    Ours {
        folders: ContentFolders,
        /// The folder `write` wrote to, as the game reads it.
        folder: CString,
    },
}

impl Icon {
    /// Our icon from `folder`, registered through the sites' functions and pointer in the loaded exe.
    ///
    /// # Safety
    /// `address` gives the addresses in the loaded exe in which discovery found `sites`.
    pub(super) unsafe fn ours(
        sites: &IconFolderSites,
        address: impl Fn(u32) -> Option<usize>,
        folder: CString,
    ) -> Option<Self> {
        Some(Self::Ours {
            // SAFETY: the caller's contract.
            folders: unsafe { ContentFolders::at(sites, address) }?,
            folder,
        })
    }

    /// The icon's path for the toolbar: ours once the game knows Retrofit's folder, else the game's own.
    ///
    /// # Safety
    /// On the main thread, from the editor's GUI build, while the game's DirectoryManager lives.
    pub(super) unsafe fn path(&self) -> &'static CStr {
        let Self::Ours { folders, folder } = self else {
            return GAME_ICON;
        };
        if REGISTERED.get().is_none() {
            // SAFETY: the caller's contract. A `false` result means the outfit pieces already registered the folder;
            // only Retrofit uses this variable.
            if unsafe { folders.register(RETROFIT_VARIABLE, folder) }.is_none() {
                log::line(
                    "editor play: the game has no DirectoryManager yet; the Play button has the game's play icon for now",
                );
                return GAME_ICON;
            }
            REGISTERED.get_or_init(|| ());
        }
        OURS
    }
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    #[test]
    fn the_icon_is_written_and_its_folder_named_with_forward_slashes() {
        let folder = TestFolder::new("icon-once");
        let written_to = write(&folder);
        let written = fs::read(folder.join(FILE_NAME));
        fs::write(folder.join(FILE_NAME), b"old").expect("an old file");
        let again = write(&folder);
        let rewritten = fs::read(folder.join(FILE_NAME));

        let named = written_to.expect("written").into_string().expect("UTF-8");
        assert!(!named.contains('\\'), "{named}");
        assert!(Path::new(&named).ends_with(folder.file_name().expect("its name")));
        assert_eq!(written.expect("written"), PNG);
        assert!(again.is_ok());
        assert_eq!(
            rewritten.expect("rewritten"),
            PNG,
            "a different file is replaced"
        );
    }

    #[test]
    fn the_same_icon_already_there_is_left_alone() {
        let folder = TestFolder::new("icon-same");
        let path = folder.join(FILE_NAME);
        fs::write(&path, PNG).expect("the icon");
        let mut permissions = fs::metadata(&path).expect("its metadata").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions.clone()).expect("read-only");
        let again = write(&folder);
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        fs::set_permissions(&path, permissions).expect("writable again");
        assert!(
            again.is_ok(),
            "a read-only file with the same bytes is not written: {again:?}"
        );
    }

    #[test]
    fn a_folder_that_cannot_take_the_file_is_the_reason() {
        let folder = TestFolder::new("icon-blocked");
        fs::create_dir_all(folder.join(FILE_NAME)).expect("a folder where the file goes");
        let why = write(&folder).expect_err("cannot write");
        assert!(why.contains("could not be written"), "{why}");
    }

    #[test]
    fn the_icon_is_a_64_px_png_named_through_retrofits_variable() {
        assert_eq!(&PNG[..8], b"\x89PNG\r\n\x1a\n");
        // IHDR's width and height, big-endian, after the signature and the chunk's length and type.
        assert_eq!(&PNG[16..24], &[0, 0, 0, 64, 0, 0, 0, 64]);
        let ours = OURS.to_str().expect("ASCII");
        let variable = RETROFIT_VARIABLE.to_str().expect("ASCII");
        assert_eq!(ours, format!("{variable}/{FILE_NAME}"));
    }

    #[test]
    fn without_our_folder_the_toolbar_gets_the_games_icon() {
        // SAFETY: the game's icon needs no game.
        assert_eq!(unsafe { Icon::Game.path() }, GAME_ICON);
    }
}
