//! The folder the panel's Workshop pictures (`crate::pictures`) are loaded from. It is registered with the game under
//! its own variable (`content_folder`) once the player's items are first listed. Without it, rows and cards keep the
//! Workshop icon.

use std::ffi::{CStr, CString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::hooks::content_folder::{self, ContentFolders};
use crate::{log, pictures};

/// The folder's key, unique to Retrofit.
const KEY: &str = "d6df191d-18df-4909-9bf9-cc8433504b6d";
const VARIABLE: &CStr = c"$CONTENT_d6df191d-18df-4909-9bf9-cc8433504b6d";

static FOLDER: OnceLock<PictureFolder> = OnceLock::new();
/// Whether the game accepted the folder; asked only once.
static TAKEN: OnceLock<bool> = OnceLock::new();

pub struct PictureFolder {
    folders: ContentFolders,
    path: PathBuf,
    /// `path` in the form the game reads.
    game_path: CString,
}

impl PictureFolder {
    /// A folder at `path`, to be registered through `folders`.
    pub fn new(folders: ContentFolders, path: &Path) -> Result<Self, String> {
        Ok(Self {
            folders,
            path: path.to_owned(),
            game_path: CString::new(content_folder::game_path(path)?)
                .map_err(|_| format!("{} holds a NUL", path.display()))?,
        })
    }
}

/// Sets the panel's picture folder.
pub fn set(folder: PictureFolder) {
    // The panel is installed only once (`mods_menu::install`).
    let _ = FOLDER.set(folder);
}

/// Called when the panel's first pictures are due or the panel opens. The first time, the folder is created and
/// registered; once the game has accepted it, picture loading starts. Must not panic.
///
/// # Safety
/// Main thread only, while the main menu is alive.
pub unsafe fn open() {
    let Some(folder) = FOLDER.get() else {
        return;
    };
    let taken = match TAKEN.get() {
        Some(&taken) => taken,
        None => {
            if let Err(error) = fs::create_dir_all(&folder.path) {
                log::line(&format!(
                    "workshop pictures: none, {} could not be made: {error}",
                    folder.path.display()
                ));
                let _ = TAKEN.set(false);
                return;
            }
            // SAFETY: the caller's contract. With no DirectoryManager yet, this is retried on the next call.
            let Some(taken) = (unsafe { folder.folders.register(VARIABLE, &folder.game_path) })
            else {
                return;
            };
            if !taken {
                log::line("workshop pictures: none, the game turned their folder down");
            }
            *TAKEN.get_or_init(|| taken)
        }
    };
    if taken {
        pictures::start(&folder.path);
    }
}

/// The texture name MyGUI uses for the picture file `file`.
pub fn texture(file: &str) -> String {
    format!("$CONTENT_{KEY}/{file}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_read_through_the_folders_variable() {
        assert_eq!(
            texture("a_280x160.png"),
            format!("{}/a_280x160.png", VARIABLE.to_str().expect("ASCII"))
        );
    }
}
