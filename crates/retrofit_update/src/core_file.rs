//! Checks a version's `retrofit_core.dll` against the SHA-256 that slots.txt records for it.

use std::io;
use std::path::Path;

use crate::{disk, layout, sha256};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CoreFile {
    /// Wrong contents, larger than any core, missing, or refused by Windows for a reason that will not pass.
    #[default]
    Damaged,
    Intact,
    /// Another program holds it open or memory is short for now, so its contents are unknown.
    Unread,
}

impl CoreFile {
    pub fn check(path: &Path, digest: &str) -> Self {
        let bytes = match disk::read_at_most(path, layout::MOST_CORE_BYTES) {
            Ok(bytes) if bytes.len() as u64 <= layout::MOST_CORE_BYTES => bytes,
            Err(error) if disk::is_passing(&error) => return Self::Unread,
            _ => return Self::Damaged,
        };
        match sha256::hex_digest(&bytes) {
            Ok(found) if found == digest => Self::Intact,
            Ok(_) => Self::Damaged,
            // Hashing touches no disk, so a failure here is a transient resource shortage.
            Err(_) => Self::Unread,
        }
    }
}

/// The SHA-256 of the core at `path`, as slots.txt records it. Fails when the file is larger than any core.
pub fn digest_of(path: &Path) -> io::Result<String> {
    let bytes = disk::read_at_most(path, layout::MOST_CORE_BYTES)?;
    if bytes.len() as u64 > layout::MOST_CORE_BYTES {
        return Err(io::Error::other("it is larger than any core"));
    }
    sha256::hex_digest(&bytes)
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::os::windows::fs::OpenOptionsExt;

    use retrofit_testfolder::TestFolder;

    use super::*;

    #[test]
    fn a_core_is_intact_damaged_or_unread() {
        let folder = TestFolder::new("core-file");
        let path = folder.join("core.dll");
        let digest = sha256::hex_digest(b"core").expect("hashed");
        let check = || CoreFile::check(&path, &digest);
        assert_eq!(check(), CoreFile::Damaged, "gone");
        fs::write(&path, b"core").expect("written");
        assert_eq!(check(), CoreFile::Intact);
        let mut alone = fs::OpenOptions::new();
        let held = alone.read(true).share_mode(0).open(&path).expect("opened");
        assert_eq!(check(), CoreFile::Unread, "another program holds it");
        drop(held);
        assert_eq!(digest_of(&path).expect("hashed"), digest);
        fs::write(&path, b"cut").expect("written");
        assert_eq!(check(), CoreFile::Damaged);
        File::create(&path)
            .and_then(|file| file.set_len(layout::MOST_CORE_BYTES + 1))
            .expect("a large file");
        assert_eq!(check(), CoreFile::Damaged, "larger than any core");
        assert!(digest_of(&path).is_err(), "larger than any core");
        fs::remove_file(&path).expect("removed");
        fs::create_dir(&path).expect("a folder in its place");
        assert_eq!(check(), CoreFile::Damaged, "Windows refuses to read it");
    }
}
