//! Writes `physics_level`, `performance_readout`, `community_skins` and the part switches back to `retrofit.ini` when
//! the player changes one in the game.
//!
//! Every line that sets the key gets the new value in place and keeps its comment; if no line sets it, the key is
//! added at the end. Every other byte stays as it was, including comments, line ends, a UTF-8 mark and text in a local
//! code page. A UTF-16 file is re-encoded as UTF-16 with its mark. The new file is flushed to disk and then renamed
//! over the old one, so a crash or a power cut leaves one or the other whole.

use std::io;
use std::path::Path;

use retrofit_update::{disk, layout};

use crate::features::Part;

use super::{
    COMMUNITY_SKINS_KEY, PERFORMANCE_READOUT_KEY, PHYSICS_LEVEL_KEY, PhysicsLevel, Readout,
};

const UTF8_MARK: &[u8] = b"\xef\xbb\xbf";
const UTF16_MARK: [u8; 2] = [0xff, 0xfe];

/// Sets `physics_level` in the file at `path`, creating the file if there is none.
pub fn store_physics_level(path: &Path, level: PhysicsLevel) -> io::Result<()> {
    store(path, PHYSICS_LEVEL_KEY, level.name())
}

/// Sets `performance_readout` in the file at `path`, creating the file if there is none.
pub fn store_performance_readout(path: &Path, readout: Readout) -> io::Result<()> {
    store(path, PERFORMANCE_READOUT_KEY, readout.name())
}

/// Sets `community_skins` in the file at `path`, creating the file if there is none.
pub fn store_community_skins(path: &Path, shown: bool) -> io::Result<()> {
    store(path, COMMUNITY_SKINS_KEY, if shown { "1" } else { "0" })
}

/// Sets `part`'s own key (`Part::key`) in the file at `path`, creating the file if there is none.
pub fn store_part(path: &Path, part: Part, on: bool) -> io::Result<()> {
    store(path, part.key(), if on { "1" } else { "0" })
}

fn store(path: &Path, key: &str, value: &str) -> io::Result<()> {
    let old = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error),
    };
    let new = with_value(&old, key, value);
    // The temporary name that the installer and the move into Retrofit's folder recognise as an interrupted write.
    disk::replace(path, &path.with_file_name(layout::INI_TEMP_FILE), &new)
}

fn with_value(file: &[u8], key: &str, value: &str) -> Vec<u8> {
    let Some(utf16) = file.strip_prefix(&UTF16_MARK) else {
        return set_lines(file, key, value);
    };
    let (pairs, _odd_byte) = utf16.as_chunks::<2>();
    let units: Vec<u16> = pairs.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
    let text = String::from_utf16_lossy(&units);
    let edited = String::from_utf8_lossy(&set_lines(text.as_bytes(), key, value)).into_owned();
    UTF16_MARK
        .into_iter()
        .chain(edited.encode_utf16().flat_map(u16::to_le_bytes))
        .collect()
}

fn set_lines(file: &[u8], key: &str, value: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(file.len() + key.len() + value.len() + 4);
    let mut found = false;
    for line in file.split_inclusive(|&byte| byte == b'\n') {
        match value_range(line, key) {
            Some((start, end)) => {
                out.extend_from_slice(&line[..start]);
                out.extend_from_slice(value.as_bytes());
                if end < line.len() && !matches!(line[end], b'\r' | b'\n') {
                    out.push(b' ');
                }
                out.extend_from_slice(&line[end..]);
                found = true;
            }
            None => out.extend_from_slice(line),
        }
    }
    if !found {
        let newline: &[u8] =
            if file.contains(&b'\n') && !file.windows(2).any(|pair| pair == b"\r\n") {
                b"\n"
            } else {
                b"\r\n"
            };
        if !file.is_empty() && !file.ends_with(b"\n") {
            out.extend_from_slice(newline);
        }
        out.extend_from_slice(key.as_bytes());
        out.push(b'=');
        out.extend_from_slice(value.as_bytes());
        out.extend_from_slice(newline);
    }
    out
}

// Finds the value in a line that sets `key`, reading the line as `parse` does: `key = value`, the key in any case,
// spaces around both, a comment after the value. The range runs from after the '=' to the comment or the line's end,
// so the replacement keeps the key as written and the comment.
fn value_range(line: &[u8], key: &str) -> Option<(usize, usize)> {
    let content_start = if line.starts_with(UTF8_MARK) {
        UTF8_MARK.len()
    } else {
        0
    };
    let equals = content_start
        + line[content_start..]
            .iter()
            .position(|&byte| byte == b'=')?;
    if !line[content_start..equals]
        .trim_ascii()
        .eq_ignore_ascii_case(key.as_bytes())
    {
        return None;
    }
    let after = &line[equals + 1..];
    let end = after
        .iter()
        .position(|&byte| matches!(byte, b'#' | b';' | b'\r' | b'\n'))
        .unwrap_or(after.len());
    Some((equals + 1, equals + 1 + end))
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::super::parse;
    use super::*;

    fn set(file: &[u8], level: PhysicsLevel) -> Vec<u8> {
        with_value(file, PHYSICS_LEVEL_KEY, level.name())
    }

    fn read(file: &[u8]) -> PhysicsLevel {
        let (text, _) = super::super::decode(file);
        parse(&text).config.physics_level
    }

    #[test]
    fn the_value_changes_in_place_and_the_rest_of_the_file_stays() {
        let file = b"# comment\r\nenabled=1\r\nphysics_level=auto\r\nsplit=on\r\n";
        let new = set(file, PhysicsLevel::Keep);
        assert_eq!(
            new,
            b"# comment\r\nenabled=1\r\nphysics_level=keep\r\nsplit=on\r\n"
        );
        assert_eq!(read(&new), PhysicsLevel::Keep);
    }

    #[test]
    fn the_key_as_written_and_a_comment_after_the_value_are_kept() {
        let new = set(
            b"  Physics_Level = KEEP # lag over Smart\n",
            PhysicsLevel::Auto,
        );
        assert_eq!(new, b"  Physics_Level =auto # lag over Smart\n");
        assert_eq!(read(&new), PhysicsLevel::Auto);
    }

    #[test]
    fn every_line_that_sets_the_key_gets_the_value_and_a_commented_one_stays() {
        let file = b"# physics_level=keep\nphysics_level=auto\nphysics_level=auto";
        let new = set(file, PhysicsLevel::Keep);
        assert_eq!(
            new,
            b"# physics_level=keep\nphysics_level=keep\nphysics_level=keep"
        );
    }

    #[test]
    fn a_missing_key_is_added_at_the_end_with_the_files_line_ends() {
        assert_eq!(
            set(b"enabled=1\r\n", PhysicsLevel::Keep),
            b"enabled=1\r\nphysics_level=keep\r\n"
        );
        assert_eq!(
            set(b"enabled=1\nsplit=on", PhysicsLevel::Keep),
            b"enabled=1\nsplit=on\nphysics_level=keep\n"
        );
        assert_eq!(set(b"", PhysicsLevel::Auto), b"physics_level=auto\r\n");
    }

    #[test]
    fn a_mark_on_the_first_line_stays_before_the_key() {
        let new = set(b"\xef\xbb\xbfphysics_level=auto\r\n", PhysicsLevel::Keep);
        assert_eq!(new, b"\xef\xbb\xbfphysics_level=keep\r\n");
        assert_eq!(read(&new), PhysicsLevel::Keep);
    }

    #[test]
    fn a_local_code_page_comment_stays_byte_for_byte() {
        // A Cyrillic comment saved in Windows-1251.
        let file = b"# \xe2\xe8\xec\xea\xed\xe5\xed\xee\r\nphysics_level=auto\r\n";
        assert_eq!(
            set(file, PhysicsLevel::Keep),
            b"# \xe2\xe8\xec\xea\xed\xe5\xed\xee\r\nphysics_level=keep\r\n"
        );
    }

    #[test]
    fn a_utf16_file_stays_utf16_with_its_mark() {
        let encode = |text: &str| -> Vec<u8> {
            UTF16_MARK
                .into_iter()
                .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
                .collect()
        };
        let new = set(
            &encode("# Grüße, café\r\nphysics_level=auto\r\n"),
            PhysicsLevel::Keep,
        );
        assert_eq!(new, encode("# Grüße, café\r\nphysics_level=keep\r\n"));
        assert_eq!(read(&new), PhysicsLevel::Keep);
    }

    #[test]
    fn the_file_is_written_whole_and_no_temporary_file_stays() {
        let dir = TestFolder::new("store");
        let path = dir.join("retrofit.ini");
        let written = (|| {
            std::fs::write(&path, b"enabled=1\r\n")?;
            store_physics_level(&path, PhysicsLevel::Keep)?;
            let first = std::fs::read(&path)?;
            store_physics_level(&path, PhysicsLevel::Auto)?;
            let second = std::fs::read(&path)?;
            let names: Vec<_> = std::fs::read_dir(&dir)?
                .map(|entry| entry.map(|entry| entry.file_name()))
                .collect::<io::Result<_>>()?;
            Ok::<_, io::Error>((first, second, names))
        })();
        let (first, second, names) = written.expect("the file is writable");
        assert_eq!(first, b"enabled=1\r\nphysics_level=keep\r\n");
        assert_eq!(second, b"enabled=1\r\nphysics_level=auto\r\n");
        assert_eq!(names, ["retrofit.ini"]);
    }

    #[test]
    fn a_missing_file_is_created_with_the_key() {
        let dir = TestFolder::new("create");
        let path = dir.join("retrofit.ini");
        let written =
            store_physics_level(&path, PhysicsLevel::Keep).and_then(|()| std::fs::read(&path));
        assert_eq!(
            written.expect("the file is created"),
            b"physics_level=keep\r\n"
        );
    }

    #[test]
    fn the_readout_is_stored_in_its_own_line_beside_the_level() {
        let dir = TestFolder::new("readout");
        let path = dir.join("retrofit.ini");
        let written = (|| {
            std::fs::write(
                &path,
                b"physics_level=keep\r\nperformance_readout=off # corner\r\n",
            )?;
            store_performance_readout(&path, Readout::Detailed)?;
            std::fs::read(&path)
        })();
        let written = written.expect("the file is writable");
        assert_eq!(
            written,
            b"physics_level=keep\r\nperformance_readout=detailed # corner\r\n"
        );
        let (text, _) = super::super::decode(&written);
        assert_eq!(parse(&text).config.performance_readout, Readout::Detailed);
    }

    #[test]
    fn each_part_is_stored_under_its_own_key_as_the_ini_reads_it() {
        let dir = TestFolder::new("parts");
        let path = dir.join("retrofit.ini");
        let written = store_part(&path, Part::Optimization, false)
            .and_then(|()| store_part(&path, Part::Outfit, true))
            .and_then(|()| store_part(&path, Part::Maps, false))
            .and_then(|()| std::fs::read(&path));
        let written = written.expect("the file is writable");
        assert_eq!(written, b"optimization=0\r\noutfit=1\r\nmaps=0\r\n");
        let (text, _) = super::super::decode(&written);
        let config = parse(&text).config;
        assert!(!config.optimization && config.outfit && !config.maps);
    }
}
