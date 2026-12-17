//! Per-test temporary folders, used by the tests of every crate in the workspace.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::{env, fs, process};

/// A new empty folder that belongs to one test. It is deleted on drop, whether the test passed or not.
#[derive(Debug)]
pub struct TestFolder(PathBuf);

impl TestFolder {
    /// `name` goes into the folder's name, so a folder left by a running test can be traced to it.
    #[must_use]
    pub fn new(name: &str) -> Self {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!("retrofit-test-{name}-{}-{number}", process::id()));
        // A killed process with the same id may have left this folder behind.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("a temp folder");
        Self(path)
    }
}

impl Deref for TestFolder {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TestFolder {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_of_one_name_are_apart_and_each_goes_with_its_files() {
        let (one, other) = (TestFolder::new("same"), TestFolder::new("same"));
        fs::write(one.join("file"), b"1").expect("a file");
        assert!(!other.join("file").exists());
        let path = one.to_path_buf();
        drop(one);
        assert!(!path.exists());
        assert!(other.is_dir());
    }
}
