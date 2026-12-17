//! The pictures' files in `DLLModules\Retrofit\pictures`: one PNG per size for each image, named by the image's hash,
//! so a name always holds the same picture (MyGUI caches a texture by its name). They are kept between runs up to a
//! size limit, and the longest unused go first.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use retrofit_update::layout;

/// The most bytes of pictures kept from one run to the next.
pub const MOST_KEPT: u64 = 128 << 20;
const PNG_START: [u8; 8] = *b"\x89PNG\r\n\x1a\n";
/// A PNG's last chunk: no data, "IEND" and its CRC.
const PNG_END: [u8; 12] = *b"\0\0\0\0IEND\xae\x42\x60\x82";

/// The file name of the image with hash `hash`, drawn `width` by `height`.
pub fn file(hash: &str, [width, height]: [i32; 2]) -> String {
    format!("{hash}_{width}x{height}.png")
}

/// The temporary name the file `name` is written under before it is renamed.
pub fn part(name: &str) -> String {
    format!(
        "{}{}",
        name.trim_end_matches(".png"),
        layout::PICTURE_PART_SUFFIX
    )
}

/// Whether `folder` holds the picture `file` as a PNG with both its start and its end. A power cut can leave a file of
/// zeros under the name.
pub fn kept(folder: &Path, file: &str) -> bool {
    whole_png(&folder.join(file)).unwrap_or(false)
}

/// Marks the picture `file` as used now, for `prune`.
pub fn used(folder: &Path, file: &str) {
    // A picture that cannot be marked is merely pruned sooner.
    let _ = File::options()
        .write(true)
        .open(folder.join(file))
        .and_then(|file| file.set_modified(SystemTime::now()));
}

fn whole_png(file: &Path) -> std::io::Result<bool> {
    let mut file = File::open(file)?;
    let (mut start, mut end) = ([0; PNG_START.len()], [0; PNG_END.len()]);
    file.read_exact(&mut start)?;
    file.seek(SeekFrom::End(-(PNG_END.len() as i64)))?;
    file.read_exact(&mut end)?;
    Ok(start == PNG_START && end == PNG_END)
}

/// Deletes the files an interrupted run left half written in `folder`, then the longest-unused pictures until at most
/// `most` bytes remain. Returns how many files stay and their total size. Only the pictures' own files are touched.
pub fn prune(folder: &Path, most: u64) -> (usize, u64) {
    let mut kept: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|name| layout::is_picture_file(name)) else {
            continue;
        };
        if name.ends_with(layout::PICTURE_PART_SUFFIX) {
            let _ = fs::remove_file(entry.path());
            continue;
        }
        if let Ok(metadata) = entry.metadata() {
            let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            kept.push((modified, metadata.len(), entry.path()));
        }
    }
    kept.sort_unstable_by(|a, b| b.cmp(a));
    let mut bytes: u64 = kept.iter().map(|(_, len, _)| len).sum();
    while bytes > most
        && let Some((_, len, file)) = kept.pop()
    {
        // A file in use or read-only stays, and is tried again at the next run.
        let _ = fs::remove_file(file);
        bytes -= len;
    }
    (kept.len(), bytes)
}

#[cfg(test)]
mod tests {
    use std::fs::FileTimes;
    use std::time::Duration;

    use super::super::tests::Folder;
    use super::*;

    const HASH: &str = "0b984e8aed388e7132fc41504d84da9f13972f97";

    #[test]
    fn a_pictures_file_is_named_by_its_hash_and_size() {
        let picture = file(HASH, [840, 680]);
        assert_eq!(picture, format!("{HASH}_840x680.png"));
        assert_eq!(part(&picture), format!("{HASH}_840x680.part"));
        for name in [&picture, &part(HASH), &part(&picture)] {
            assert!(layout::is_picture_file(name), "{name}");
        }
    }

    #[test]
    fn a_picture_is_kept_only_whole() {
        let folder = Folder::new("kept");
        let picture = file(HASH, [4, 4]);
        assert!(!kept(&folder.0, &picture), "no file");
        let png = [&PNG_START[..], b"pixels", &PNG_END].concat();
        fs::write(folder.0.join(&picture), &png).expect("written");
        assert!(kept(&folder.0, &picture));
        for cut in [
            vec![0; png.len()],
            png[..png.len() - 1].to_vec(),
            png[1..].to_vec(),
            Vec::new(),
        ] {
            fs::write(folder.0.join(&picture), &cut).expect("written");
            assert!(!kept(&folder.0, &picture), "{cut:?}");
        }
    }

    #[test]
    fn the_pictures_unused_the_longest_go_until_the_rest_fits_and_nothing_else_is_touched() {
        let folder = Folder::new("prune");
        let file = |name: &str, len: usize, age: u64| {
            let path = folder.0.join(name);
            fs::write(&path, vec![1; len]).expect("written");
            let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000 - age);
            (File::options().write(true).open(&path))
                .and_then(|file| file.set_times(FileTimes::new().set_modified(modified)))
                .expect("an old time");
        };
        let named = |digit: char| format!("{}_280x160.png", digit.to_string().repeat(40));
        file(&named('1'), 100, 30);
        file(&named('2'), 100, 10);
        file(&named('3'), 100, 20);
        file(&part(HASH), 100, 1);
        file("player.png", 1000, 99);
        assert_eq!(prune(&folder.0, 300), (3, 300), "they fit");
        assert!(!folder.0.join(part(HASH)).exists(), "a cut write");
        assert_eq!(prune(&folder.0, 299), (2, 200));
        let there = |name: &str| folder.0.join(name).exists();
        assert_eq!(
            [&named('1'), &named('2'), &named('3'), "player.png"].map(there),
            [false, true, true, true]
        );
        used(&folder.0, &named('3'));
        assert_eq!(prune(&folder.0, 100), (1, 100));
        assert!(there(&named('3')), "used since");
        assert_eq!(prune(&folder.0.join("none"), 1), (0, 0));
    }
}
