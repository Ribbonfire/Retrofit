//! Bounded file reads, crash-safe file replacement and paths in the form Win32 calls take.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

use windows_sys::Win32::Foundation::{
    ERROR_COMMITMENT_LIMIT, ERROR_LOCK_VIOLATION, ERROR_NO_SYSTEM_RESOURCES,
    ERROR_NOT_ENOUGH_MEMORY, ERROR_OUTOFMEMORY, ERROR_SHARING_VIOLATION,
};

/// `path` as a NUL-terminated UTF-16 string.
pub fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

/// Reads the file at `path`, stopping one byte past `most` so the caller can see that a file is too long and refuse it.
pub fn read_at_most(path: &Path, most: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(most.saturating_add(1))
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Whether `error` is transient: another program holds the file, or memory is short. A later read of the same file may
/// succeed.
pub fn is_passing(error: &io::Error) -> bool {
    let codes = [
        ERROR_SHARING_VIOLATION,
        ERROR_LOCK_VIOLATION,
        ERROR_NOT_ENOUGH_MEMORY,
        ERROR_OUTOFMEMORY,
        ERROR_NO_SYSTEM_RESOURCES,
        ERROR_COMMITMENT_LIMIT,
    ];
    // A failed buffer allocation carries no OS error code.
    error.kind() == io::ErrorKind::OutOfMemory
        || (error.raw_os_error()).is_some_and(|code| codes.contains(&(code as u32)))
}

/// Writes `bytes` to `temporary` in the same folder, flushes it and renames it over `path`, so a power cut leaves
/// either the old file or the new one. Without the flush, the cut can keep the rename but lose the data, leaving an empty
/// file. `temporary` is opened exclusively: when two games write the same file at once, one or both fail and `path`
/// stays whole.
pub fn replace(path: &Path, temporary: &Path, bytes: &[u8]) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .open(temporary)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(temporary, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(temporary);
        })
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    #[test]
    fn a_file_is_replaced_whole_and_one_that_cannot_be_leaves_nothing_beside_it() {
        let folder = TestFolder::new("disk");
        fs::create_dir_all(folder.join("taken")).expect("a test folder");
        let (file, temporary) = (folder.join("a.txt"), folder.join("a.tmp"));
        fs::write(&file, b"old").expect("an old file");
        let written = replace(&file, &temporary, b"new one");
        let found = fs::read(&file);
        let refused = replace(&folder.join("taken"), &temporary, b"new");
        let left = temporary.exists();
        let (whole, cut) = (read_at_most(&file, 7), read_at_most(&file, 2));
        written.expect("written");
        assert_eq!(found.expect("read back"), b"new one");
        assert!(refused.is_err() && !left);
        assert_eq!(whole.expect("read"), b"new one");
        assert_eq!(cut.expect("read"), b"new");
    }

    #[test]
    fn two_writers_of_one_file_never_leave_half_of_either() {
        let folder = TestFolder::new("disk-two");
        let (file, temporary) = (folder.join("a.txt"), folder.join("a.tmp"));
        let texts = [vec![b'a'; 10], vec![b'b'; 400]];
        fs::write(&file, &texts[0]).expect("a file");
        std::thread::scope(|scope| {
            let writers = texts.each_ref().map(|text| {
                let (file, temporary) = (&file, &temporary);
                scope.spawn(move || {
                    for _ in 0..200 {
                        // When the two collide, one fails and changes nothing.
                        let _ = replace(file, temporary, text);
                    }
                })
            });
            while writers.iter().any(|writer| !writer.is_finished()) {
                // Windows refuses a read that races the rename.
                if let Ok(found) = fs::read(&file) {
                    assert!(texts.contains(&found), "{found:?}");
                }
            }
        });
        assert!(texts.contains(&fs::read(&file).expect("a whole file")));
    }

    #[test]
    fn a_held_file_and_short_memory_pass_and_a_damaged_or_missing_one_does_not() {
        for (code, passing) in [
            (8, true),
            (14, true),
            (32, true),
            (33, true),
            (1450, true),
            (1455, true),
            (2, false),
            (5, false),
            (23, false),
            (126, false),
            (193, false),
        ] {
            let error = io::Error::from_raw_os_error(code);
            assert_eq!(is_passing(&error), passing, "{error}");
        }
        assert!(is_passing(&io::ErrorKind::OutOfMemory.into()));
        assert!(!is_passing(&io::Error::other("anything else")));
    }
}
