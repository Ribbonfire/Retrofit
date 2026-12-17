//! A single number for the current state of a skin's files: a hash over each file's path, size and modification time.
//! A Workshop update rewrites the files it changes, so an updated skin gets a new stamp. Only metadata is read, never
//! file contents.

use std::path::Path;
use std::time::UNIX_EPOCH;

// 64-bit FNV-1a. Stamps are stored on disk and compared by later builds, so the algorithm is pinned here; std's
// hasher is unspecified and may change between Rust versions.
const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

/// Stamps `files` (paths inside `folder` with forward slashes) in the given order. A file whose metadata cannot be read
/// hashes as missing, which is a distinct state.
pub fn stamp<'a>(folder: &Path, files: impl IntoIterator<Item = &'a str>) -> u64 {
    let mut hash = OFFSET;
    for file in files {
        let metadata = folder.join(file).metadata().ok();
        let size = (metadata.as_ref()).map_or(u64::MAX, |metadata| metadata.len());
        let written = (metadata.and_then(|metadata| metadata.modified().ok()))
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(u128::MAX, |since| since.as_nanos());
        hash = fnv(hash, file.as_bytes());
        hash = fnv(hash, &[0]);
        hash = fnv(hash, &size.to_le_bytes());
        hash = fnv(hash, &written.to_le_bytes());
    }
    hash
}

// Continues `hash` over `bytes`.
fn fnv(hash: u64, bytes: &[u8]) -> u64 {
    (bytes.iter()).fold(hash, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(PRIME)
    })
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File, FileTimes};
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::files::tests::Folder;

    fn written_at(path: &Path, seconds: u64) {
        let file = (File::options().write(true).open(path)).expect("the test's file");
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        (file.set_times(FileTimes::new().set_modified(time))).expect("its time");
    }

    #[test]
    fn the_hash_is_fnv_1a_64() {
        // Reference vectors from the FNV authors.
        assert_eq!(stamp(Path::new("D:/none"), []), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv(OFFSET, b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv(OFFSET, b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn a_rewritten_resized_or_gone_file_changes_the_stamp_and_nothing_else_does() {
        let folder = Folder::new("stamp");
        let mesh = folder.0.join("mesh/hat.dae");
        fs::create_dir_all(mesh.parent().expect("a folder")).expect("its folder");
        fs::write(&mesh, b"<COLLADA/>").expect("a file");
        fs::write(folder.0.join("hat.rend"), b"{}").expect("a file");
        written_at(&mesh, 1_700_000_000);
        let files = ["hat.rend", "mesh/hat.dae"];
        let first = stamp(&folder.0, files);
        assert_eq!(stamp(&folder.0, files), first, "read twice");
        fs::write(folder.0.join("Cache.mco"), b"compiled").expect("a file it does not use");
        assert_eq!(stamp(&folder.0, files), first, "a file it does not use");

        written_at(&mesh, 1_700_000_001);
        let rewritten = stamp(&folder.0, files);
        assert_ne!(rewritten, first, "rewritten");
        fs::write(&mesh, b"<COLLADA />").expect("a longer file");
        written_at(&mesh, 1_700_000_001);
        let resized = stamp(&folder.0, files);
        assert_ne!(resized, rewritten, "resized");
        fs::remove_file(&mesh).expect("gone");
        assert_ne!(stamp(&folder.0, files), resized, "gone");
    }

    #[test]
    fn the_files_order_and_names_count() {
        let folder = Folder::new("stamp_order");
        fs::write(folder.0.join("a"), b"1").expect("a file");
        fs::write(folder.0.join("b"), b"1").expect("a file");
        written_at(&folder.0.join("a"), 1_700_000_000);
        written_at(&folder.0.join("b"), 1_700_000_000);
        assert_ne!(stamp(&folder.0, ["a", "b"]), stamp(&folder.0, ["b", "a"]));
        assert_ne!(stamp(&folder.0, ["a"]), stamp(&folder.0, ["b"]));
    }
}
