//! `cargo xtask package`: builds `dist\Retrofit-<version><tag>.zip`, a single folder a player can unpack anywhere, and
//! writes its SHA-256 to `dist\Retrofit-<version><tag>.zip.sha256`. The tag is empty for `--release`, and `-unbound`
//! with no flag (`Flavor::tag`). The folder, named like the zip, holds:
//!
//! ```text
//! README.txt  CHANGELOG.txt  THIRD_PARTY_NOTICES.txt
//! DLLModules\retrofit.dll  DLLModules\Retrofit\retrofit.ini  DLLModules\Retrofit\slots.txt
//! DLLModules\Retrofit\<version>\retrofit_core.dll    (DLLModules is what a player copies into the game)
//! ```
//!
//! Text files get CRLF line endings so Notepad displays them correctly. A file that contains a local path is refused
//! (see `leak`). The zip is made by Windows' own `tar.exe` (bsdtar, in System32 since Windows 10 1803), which writes
//! forward slashes in entry names.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, ensure};

use retrofit_update::{layout, sha256};

use crate::keys::OwnerKey;
use crate::release::{self, Built, Flavor};
use crate::{leak, modules};

/// The default settings file. The package ships it, and `deploy` adds it where no settings exist yet.
pub const DEFAULT_INI: &str = r"package\retrofit.ini";
/// The third-party licence notices for the built files: the name they ship under and their source in the workspace.
pub const LICENCES: (&str, &str) = ("THIRD_PARTY_NOTICES.txt", "THIRD_PARTY_NOTICES.md");
const NAME: &str = "Retrofit";
const MODULES: &str = "DLLModules";
// Text files: path inside the package, source in the workspace.
const TEXTS: [(&str, &str); 4] = [
    ("README.txt", r"package\README.txt"),
    ("CHANGELOG.txt", "CHANGELOG.md"),
    LICENCES,
    ("DLLModules/Retrofit/retrofit.ini", DEFAULT_INI),
];
/// Retrofit's own licence, appended to every shipped copy of the notices.
pub const GPL: &str = "LICENSE";

#[derive(Debug)]
pub struct Packaged {
    zip: PathBuf,
    digest: String,
}

impl Packaged {
    pub fn summary(&self) -> String {
        format!("packaged {}\nSHA-256 {}", self.zip.display(), self.digest)
    }
}

/// Packages `built`, a `flavor` build, with the text files from `root`. Fails if any file contains one of the private
/// halves in `kept`.
pub fn package(root: &Path, built: &Built, flavor: Flavor, kept: &[OwnerKey]) -> Result<Packaged> {
    let folder = format!("{NAME}-{}{}", env!("CARGO_PKG_VERSION"), flavor.tag());
    let staging = root.join("target").join("package");
    let staged = staging.join(&folder);
    stage(root, built, &staged)?;
    let mut files: Vec<PathBuf> = modules::written()
        .iter()
        .map(|inside| staged.join(MODULES).join(inside))
        .collect();
    files.extend(TEXTS.iter().map(|(inside, _)| staged.join(inside)));
    leak::refuse_local_paths(&files, &leak::local_paths(root))?;
    leak::refuse_private_halves(&files, kept)?;
    let is_dll = |file: &&PathBuf| file.extension().is_some_and(|kind| kind == "dll");
    for dll in files.iter().filter(is_dll) {
        let bytes = std::fs::read(dll).with_context(|| format!("{} unreadable", dll.display()))?;
        release::refuse_other_build(root, flavor, dll, &bytes, 1)?;
    }

    let dist = root.join("dist");
    std::fs::create_dir_all(&dist).with_context(|| format!("{} not made", dist.display()))?;
    let zip = dist.join(format!("{folder}.zip"));
    let digest_file = dist.join(format!("{folder}.zip.sha256"));
    // Remove both up front, so a failed run never leaves an old digest next to a missing or different zip.
    for old in [&zip, &digest_file] {
        if old.exists() {
            std::fs::remove_file(old).with_context(|| format!("{} not replaced", old.display()))?;
        }
    }
    tar(
        &["-a", "-c", "-f"],
        &zip,
        &["-C", &path_text(&staging)?, &folder],
    )?;
    check_listing(&zip, &folder)?;

    let bytes = std::fs::read(&zip).with_context(|| format!("{} unreadable", zip.display()))?;
    let digest = sha256::hex_digest(&bytes)?;
    let file_name = zip
        .file_name()
        .and_then(|name| name.to_str())
        .context("the zip's own name")?;
    std::fs::write(&digest_file, format!("{digest}  {file_name}\n"))
        .context("the .sha256 file not written")?;
    Ok(Packaged { zip, digest })
}

// Recreates the package folder at `folder`.
fn stage(root: &Path, built: &Built, folder: &Path) -> Result<()> {
    if folder.exists() {
        std::fs::remove_dir_all(folder)
            .with_context(|| format!("{} not cleared", folder.display()))?;
    }
    let modules = folder.join(MODULES);
    std::fs::create_dir_all(&modules).with_context(|| format!("{} not made", folder.display()))?;
    modules::write(built, &modules)?;
    for (inside, source) in TEXTS {
        let text = if (inside, source) == LICENCES {
            licences(root)?
        } else {
            let source = root.join(source);
            let text = std::fs::read(&source)
                .with_context(|| format!("{} unreadable", source.display()))?;
            windows_line_ends(&text)
        };
        std::fs::write(folder.join(inside), text)
            .with_context(|| format!("{inside} not written"))?;
    }
    Ok(())
}

/// The licence file every package, setup and Workshop item ships: the third-party notices, then the GPL's full text,
/// with Windows line ends.
pub fn licences(root: &Path) -> Result<Vec<u8>> {
    let mut text = Vec::new();
    for source in [LICENCES.1, GPL] {
        let path = root.join(source);
        let part =
            std::fs::read(&path).with_context(|| format!("{} unreadable", path.display()))?;
        if !text.is_empty() {
            text.extend_from_slice(b"\n\n");
        }
        text.extend_from_slice(&part);
    }
    Ok(windows_line_ends(&text))
}

/// Turns every bare LF in `text` into CRLF, for Notepad.
pub fn windows_line_ends(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + text.len() / 32);
    for (index, &byte) in text.iter().enumerate() {
        if byte == b'\n' && (index == 0 || text[index - 1] != b'\r') {
            out.push(b'\r');
        }
        out.push(byte);
    }
    out
}

fn check_listing(zip: &Path, folder: &str) -> Result<()> {
    let listing = tar(&["-t", "-f"], zip, &[])?;
    let mut found: Vec<&str> = listing
        .lines()
        .map(|entry| entry.trim_end_matches('/'))
        .filter(|entry| !entry.is_empty())
        .collect();
    found.sort_unstable();
    let versions = format!("{folder}/{MODULES}/{}", layout::FOLDER);
    let mut expected = vec![
        folder.to_owned(),
        format!("{folder}/{MODULES}"),
        format!("{versions}/{}", modules::version()),
        versions,
    ];
    expected.extend(
        modules::written()
            .iter()
            .map(|inside| format!("{folder}/{MODULES}/{inside}")),
    );
    expected.extend(TEXTS.iter().map(|(inside, _)| format!("{folder}/{inside}")));
    expected.sort_unstable();
    ensure!(
        found == expected,
        "the zip lists {found:?}, expected {expected:?}"
    );
    Ok(())
}

// Runs Windows' tar.exe with `before`, the archive path and `after` as arguments, and returns its stdout.
fn tar(before: &[&str], zip: &Path, after: &[&str]) -> Result<String> {
    let system = std::env::var_os("SystemRoot").context("SystemRoot is not set")?;
    // Full path: a Git or MSYS tar earlier in PATH cannot write zip archives.
    let exe = Path::new(&system).join("System32").join("tar.exe");
    let output = Command::new(&exe)
        .args(before)
        .arg(zip)
        .args(after)
        .output()
        .with_context(|| format!("{} did not start", exe.display()))?;
    ensure!(
        output.status.success(),
        "tar.exe failed ({}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn path_text(path: &Path) -> Result<String> {
    path.to_str()
        .map(str::to_owned)
        .with_context(|| format!("{} is not valid Unicode", path.display()))
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;
    use retrofit_update::verify;

    use super::*;

    struct Workspace {
        root: TestFolder,
        built: Built,
    }

    impl Workspace {
        fn new(name: &str) -> Self {
            let root = TestFolder::new(name);
            std::fs::create_dir_all(root.join("package")).expect("a temp workspace");
            for (inside, source) in TEXTS {
                std::fs::write(root.join(source), format!("{inside}\nsecond line\n"))
                    .expect("a stand-in text");
            }
            std::fs::write(root.join(GPL), "GPL\n").expect("a stand-in licence");
            let built = Built {
                loader: root.join("loader.dll"),
                core: root.join("core.dll"),
            };
            for (dll, text) in [(&built.loader, "loader"), (&built.core, "core")] {
                let bytes = release::stand_in(&root, Flavor::ReleaseItem(1), text);
                std::fs::write(dll, bytes).expect("a stand-in DLL");
            }
            Self { root, built }
        }
    }

    #[test]
    fn the_zip_holds_one_folder_with_every_file_and_its_digest_is_written() {
        let workspace = Workspace::new("zip");
        let packaged = package(
            &workspace.root,
            &workspace.built,
            Flavor::ReleaseItem(1),
            &[],
        )
        .expect("packaged");
        let folder = format!("{NAME}-{}", env!("CARGO_PKG_VERSION"));
        assert_eq!(
            packaged.zip,
            workspace.root.join("dist").join(format!("{folder}.zip"))
        );
        let bytes = std::fs::read(&packaged.zip).expect("the zip");
        assert_eq!(&bytes[..4], b"PK\x03\x04", "a zip archive");
        let line = std::fs::read_to_string(
            workspace
                .root
                .join("dist")
                .join(format!("{folder}.zip.sha256")),
        )
        .expect("the digest file");
        assert_eq!(
            line,
            format!(
                "{}  {folder}.zip\n",
                sha256::hex_digest(&bytes).expect("hashed")
            )
        );
        let readme = std::fs::read(
            workspace
                .root
                .join("target")
                .join("package")
                .join(&folder)
                .join("README.txt"),
        )
        .expect("the staged README");
        assert_eq!(readme, b"README.txt\r\nsecond line\r\n");
    }

    #[test]
    fn a_file_naming_this_machine_is_refused_and_nothing_is_packaged() {
        let workspace = Workspace::new("leak");
        let path = workspace.root.display().to_string();
        std::fs::write(
            workspace.root.join("CHANGELOG.md"),
            format!("built in {path}\n"),
        )
        .expect("a leaking text");
        let refused = package(
            &workspace.root,
            &workspace.built,
            Flavor::ReleaseItem(1),
            &[],
        )
        .expect_err("refused");
        assert!(refused.to_string().contains("names a path"), "{refused}");
        assert!(!workspace.root.join("dist").exists());
    }

    #[test]
    fn a_private_key_or_another_build_is_refused_and_nothing_is_packaged() {
        let workspace = Workspace::new("refused");
        let refused = |flavor, kept: &[OwnerKey]| {
            package(&workspace.root, &workspace.built, flavor, kept)
                .expect_err("refused")
                .to_string()
        };
        let why = refused(Flavor::ReleaseItem(2), &[]);
        assert!(why.contains("is not the build asked for"), "{why}");
        let secret = [0x3c; verify::KEY_BYTES];
        std::fs::write(
            workspace.root.join("CHANGELOG.md"),
            format!("signed with {}\n", verify::to_hex(&secret)),
        )
        .expect("a leaking text");
        let kept = [OwnerKey::from_secret("the first", &mut { secret })];
        let why = refused(Flavor::ReleaseItem(1), &kept);
        assert!(why.contains("the private half kept in the first"), "{why}");
        assert!(!workspace.root.join("dist").exists());
    }

    #[test]
    fn line_ends_become_crlf_once() {
        assert_eq!(windows_line_ends(b"a\nb\r\nc"), b"a\r\nb\r\nc");
        assert_eq!(windows_line_ends(b"\n\n"), b"\r\n\r\n");
        assert_eq!(windows_line_ends(b""), b"");
    }
}
