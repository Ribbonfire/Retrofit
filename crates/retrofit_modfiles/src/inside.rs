//! Paths written in a mod's files, confined to the mod's own folder.
//!
//! A path is checked twice: as text when it is parsed, and again on disk when it is opened, where links are refused
//! and the canonical path must still lie under the mod's folder.

use std::fmt;
use std::fs::File;
use std::path::{Path, PathBuf};

/// The longest path accepted, not counting a leading `$CONTENT_DATA/`.
const PATH_CHARS: usize = 160;
/// How the game's files refer to the mod's own folder.
const CONTENT_DATA: &str = "$CONTENT_DATA/";
/// Names Windows opens as devices in any folder and with any extension.
const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];
const NUMBERED_DEVICES: [&str; 2] = ["COM", "LPT"];

/// A validated relative path with `/` separators.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ModPath(String);

impl ModPath {
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        let text = text.strip_prefix(CONTENT_DATA).unwrap_or(text);
        if text.len() > PATH_CHARS {
            return Err("the path is too long");
        }
        if text.contains('\\') {
            return Err("a folder's slash is /");
        }
        if text
            .chars()
            .any(|c| bends_a_line(c) || "<>:\"|?*".contains(c))
        {
            return Err("a path inside the mod's folder was expected");
        }
        for part in text.split('/') {
            // Windows strips trailing dots and spaces from a name, so the file it opens would not be the one checked.
            if part.is_empty() || part.ends_with(['.', ' ']) || part.starts_with(' ') {
                return Err("a path inside the mod's folder was expected");
            }
            if is_device(part) {
                return Err("the path has a name Windows keeps for a device");
            }
        }
        Ok(Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether the file name ends in `kind` (".rend", ".png"), ignoring ASCII case.
    pub fn is_kind(&self, kind: &str) -> bool {
        self.0.to_ascii_lowercase().ends_with(kind)
    }

    /// Opens the file after [`find`] confirms it is a regular file inside `root`.
    pub fn open(&self, root: &Path) -> Result<File, String> {
        let (_, file) = find(root, &self.0)?;
        File::open(file).map_err(|error| error.to_string())
    }

    /// The file's size in bytes, with the same checks as [`open`](Self::open).
    pub fn size(&self, root: &Path) -> Result<u64, String> {
        find(root, &self.0).map(|(size, _)| size)
    }
}

impl fmt::Display for ModPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Resolves a checked path inside `root` to its size and canonical path. Any link below `root` is refused before
/// it is followed, since it may point anywhere, including a network share.
pub fn find(root: &Path, inside: &str) -> Result<(u64, PathBuf), String> {
    let text = |error: std::io::Error| error.to_string();
    let mut path = root.to_path_buf();
    for part in inside.split('/') {
        path.push(part);
        if path.symlink_metadata().map_err(text)?.is_symlink() {
            return Err("a link is in the path".to_owned());
        }
    }
    let root = root.canonicalize().map_err(text)?;
    let file = path.canonicalize().map_err(text)?;
    if !file.starts_with(&root) {
        return Err("the file lies outside the mod's folder".to_owned());
    }
    let metadata = file.metadata().map_err(text)?;
    if !metadata.is_file() {
        return Err("it is not a file".to_owned());
    }
    Ok((metadata.len(), file))
}

/// Characters that must not reach a log line: control characters end it, and the bidi marks reorder its text.
pub fn bends_a_line(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn is_device(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).trim_end();
    let is = |name: &str| stem.eq_ignore_ascii_case(name);
    DEVICES.into_iter().any(is)
        || NUMBERED_DEVICES.into_iter().any(|device| {
            stem.get(..device.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(device))
                && is_one_digit(&stem[device.len()..])
        })
}

// Windows also accepts the superscript digits 1, 2 and 3 as a device number.
fn is_one_digit(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(
        chars.next(),
        Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}')
    ) && chars.next().is_none()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use retrofit_testfolder::TestFolder;

    use super::*;

    #[test]
    fn a_path_inside_the_mod_is_taken() {
        for (text, kept) in [
            ("a.rend", "a.rend"),
            ("Skins/Engine 1.REND", "Skins/Engine 1.REND"),
            ("$CONTENT_DATA/Skins/a.rend", "Skins/a.rend"),
            (
                "Skins/\u{437}\u{432}\u{443}\u{43a}.rend",
                "Skins/\u{437}\u{432}\u{443}\u{43a}.rend",
            ),
            ("a..b.rend", "a..b.rend"),
            (".hidden.rend", ".hidden.rend"),
            ("console/com10.rend", "console/com10.rend"),
            ("Skins/hat.rend", "Skins/hat.rend"),
        ] {
            assert_eq!(
                ModPath::parse(text).map(|path| path.to_string()),
                Ok(kept.to_owned()),
                "{text}"
            );
        }
    }

    #[test]
    fn a_path_that_could_leave_the_mod_is_refused() {
        for text in [
            "",
            ".rend/",
            "..",
            "../a.rend",
            "a/../../b.rend",
            "a/./b.rend",
            "./a.rend",
            "/a.rend",
            "//server/share/a.rend",
            "a//b.rend",
            "\\a.rend",
            "..\\a.rend",
            "\\\\server\\share\\a.rend",
            "\\\\?\\C:\\a.rend",
            "C:/a.rend",
            "C:a.rend",
            "a.rend:stream.rend",
            "http://host/a.rend",
            "$CONTENT_0a1b2c3d-4e5f-6789-abcd-ef0123456789/a.rend:x",
            "$CONTENT_DATA/../a.rend",
            "$CONTENT_DATA//a.rend",
            "a?.rend",
            "a*.rend",
            "a\0.rend",
            "a\n.rend",
            "a\u{85}.rend",
            "a\u{200e}.rend",
            "a\u{200f}.rend",
            "a\u{2028}.rend",
            "a\u{202e}.rend",
            "a\u{2066}.rend",
            "a\u{2069}.rend",
            "... /a.rend",
            "a./b.rend",
            "a /b.rend",
            " a.rend",
            "a.rend.",
            "a.rend ",
        ] {
            assert!(ModPath::parse(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn a_device_is_refused_under_any_name_windows_takes_it_by() {
        for text in [
            "con.rend",
            "CON.a.rend",
            "Skins/nul.rend",
            "aux.rend",
            "prn.rend",
            "conin$.rend",
            "ConOut$.rend",
            "com1.rend",
            "LPT9.rend",
            "com0.rend",
            "com\u{b9}.rend",
            "lpt\u{b3}.rend",
            "nul .rend",
            "nul/a.rend",
        ] {
            assert_eq!(
                ModPath::parse(text),
                Err("the path has a name Windows keeps for a device"),
                "{text}"
            );
        }
    }

    #[test]
    fn a_path_is_bounded_and_knows_its_kind() {
        let long = |chars: usize| "a".repeat(chars - 4) + ".png";
        assert!(ModPath::parse(&long(PATH_CHARS)).is_ok());
        assert_eq!(
            ModPath::parse(&long(PATH_CHARS + 1)),
            Err("the path is too long")
        );
        let path = ModPath::parse("Icons/Hat.PNG").expect("a checked path");
        assert!(path.is_kind(".png"));
        assert!(!path.is_kind(".rend"));
    }

    struct Folder(TestFolder);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = TestFolder::new(name);
            fs::create_dir_all(folder.join("mod/Skins")).expect("a folder for the test");
            fs::create_dir_all(folder.join("other")).expect("a folder for the test");
            fs::write(folder.join("mod/Skins/a.rend"), b"123").expect("a file for the test");
            fs::write(folder.join("other/b.rend"), b"4567").expect("a file for the test");
            Self(folder)
        }
    }

    #[test]
    fn a_file_is_found_inside_its_folder_only() {
        let folder = Folder::new("find");
        let root = folder.0.join("mod");
        let path = |text| ModPath::parse(text).expect("a checked path");
        assert_eq!(path("Skins/a.rend").size(&root), Ok(3));
        assert!(path("Skins/a.rend").open(&root).is_ok());
        assert!(path("Skins/none.rend").open(&root).is_err());
        fs::create_dir(root.join("folder.rend")).expect("a folder for the test");
        assert_eq!(
            path("folder.rend").size(&root),
            Err("it is not a file".to_owned())
        );
    }

    #[test]
    fn a_link_out_of_the_folder_is_refused() {
        let folder = Folder::new("link");
        let root = folder.0.join("mod");
        // A junction needs no elevated rights, and cmd's mklink can make one.
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(root.join("Linked"))
            .arg(folder.0.join("other"))
            .output()
            .expect("the shell ran");
        assert!(made.status.success(), "{made:?}");
        let path = ModPath::parse("Linked/b.rend").expect("a checked path");
        let refused = path.size(&root);
        // Remove the junction itself first, so deleting the test folder does not follow it.
        fs::remove_dir(root.join("Linked")).expect("the junction was removed");
        assert_eq!(refused, Err("a link is in the path".to_owned()));
    }
}
