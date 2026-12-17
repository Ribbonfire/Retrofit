//! The Workshop item's folder as a feed. It holds the same files the HTTP feed serves, kept current on disk by Steam.
//! The check asks only for fixed names and the signed manifest's asset, so every name must be a bare file name.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use retrofit_update::disk;

use super::check::Feed;
use crate::http::FetchError;

pub struct FolderFeed {
    folder: PathBuf,
}

impl FolderFeed {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }
}

impl Feed for FolderFeed {
    fn get(&mut self, name: &str, most: u64) -> Result<Vec<u8>, FetchError> {
        // A bare file name only, so nothing outside the folder can be read.
        if Path::new(name).file_name() != Some(OsStr::new(name)) {
            return Err(FetchError::Unreachable(format!("{name}: not a file name")));
        }
        let bytes = disk::read_at_most(&self.folder.join(name), most)
            .map_err(|error| FetchError::Unreachable(format!("{name}: {error}")))?;
        if bytes.len() as u64 > most {
            return Err(FetchError::TooLarge);
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use retrofit_testfolder::TestFolder;

    use super::*;

    struct Folder(TestFolder);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = TestFolder::new(name);
            fs::create_dir_all(path.join("item")).expect("a test folder");
            Self(path)
        }

        fn feed(&self) -> FolderFeed {
            FolderFeed::new(self.0.join("item"))
        }
    }

    #[test]
    fn a_file_is_read_up_to_its_cap_and_refused_past_it() {
        let folder = Folder::new("cap");
        fs::write(folder.0.join("item").join("core.dll"), b"MZ core").expect("a file");
        assert_eq!(folder.feed().get("core.dll", 7), Ok(b"MZ core".to_vec()));
        assert_eq!(folder.feed().get("core.dll", 6), Err(FetchError::TooLarge));
        assert_eq!(
            folder.feed().get("core.dll", u64::MAX),
            Ok(b"MZ core".to_vec())
        );
    }

    #[test]
    fn a_missing_file_is_unreachable_and_named() {
        let folder = Folder::new("missing");
        let Err(FetchError::Unreachable(why)) = folder.feed().get("retrofit-update.txt", 4096)
        else {
            panic!("not unreachable");
        };
        assert!(why.starts_with("retrofit-update.txt: "), "{why}");
    }

    #[test]
    fn a_name_that_leaves_the_folder_is_never_read() {
        let folder = Folder::new("outside");
        fs::write(folder.0.join("outside.dll"), b"MZ elsewhere").expect("a file beside the item");
        for name in [
            "../outside.dll",
            "..\\outside.dll",
            "..",
            ".",
            "",
            "sub/core.dll",
        ] {
            assert_eq!(
                folder.feed().get(name, 4096),
                Err(FetchError::Unreachable(format!("{name}: not a file name"))),
                "{name}"
            );
        }
        let absolute = folder.0.join("outside.dll");
        let absolute = absolute.to_str().expect("a UTF-8 temp path");
        assert!(matches!(
            folder.feed().get(absolute, 4096),
            Err(FetchError::Unreachable(why)) if why.ends_with("not a file name")
        ));
    }
}
