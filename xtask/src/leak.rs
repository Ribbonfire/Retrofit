//! Checks that keep things out of shipped files: local paths, test builds and private keys.
//!
//! A file that contains the user's profile path or the folder around the workspace would tie the package to the
//! machine it was built on and reveal that machine's layout to players.

use std::path::Path;

use anyhow::{Context, Result, bail};
use retrofit_update::verify;
use zeroize::Zeroizing;

use crate::keys::OwnerKey;

/// The local paths a package must not contain, with either slash: the user's profile and the parent folder of the
/// workspace, which also covers sibling folders. For a workspace at a drive root the workspace itself is used instead,
/// since the drive root would match every path on it.
pub fn local_paths(root: &Path) -> Vec<String> {
    let around = root
        .parent()
        .filter(|parent| parent.parent().is_some())
        .unwrap_or(root);
    let mut paths: Vec<String> = std::env::var("USERPROFILE").into_iter().collect();
    paths.extend(around.to_str().map(str::to_owned));
    with_both_slashes(&paths)
}

fn with_both_slashes(paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .filter(|path| !path.is_empty())
        .flat_map(|path| [path.replace('/', r"\"), path.replace('\\', "/")])
        .collect()
}

/// Fails if any of `files` contains one of `paths`.
pub fn refuse_local_paths(files: &[impl AsRef<Path>], paths: &[String]) -> Result<()> {
    if let Some((file, path)) = first_mention(files, paths)? {
        bail!(
            "{} names a path of this machine ({path}); nothing was packaged",
            file.display()
        );
    }
    Ok(())
}

/// The feed address of the `local-feed` test build (see `crates/retrofit/src/update.rs`). Such a core accepts an update
/// from any process listening there.
const TEST_FEED_MARK: &str = "127.0.0.1:8765";

/// The log line of the `forced-fault` test build (see `crates/retrofit/src/crash/forced.rs`). Such a core crashes the
/// game on purpose.
const FORCED_FAULT_MARK: &str = "forced-fault test build";

/// Fails if any of `files` is a test build: one that crashes on purpose, polls the local test feed, or carries the open
/// test key (by name or public half, see `crates/retrofit_update/src/verify.rs`). A build with the test key accepts a
/// manifest anyone can sign.
pub fn refuse_test_builds(files: &[impl AsRef<Path>]) -> Result<()> {
    for (build, mark) in [
        ("local-feed", TEST_FEED_MARK),
        ("forced-fault", FORCED_FAULT_MARK),
    ] {
        if let Some((file, _)) = first_mention(files, &[mark])? {
            bail!(
                "{} is a {build} test build (it holds \"{mark}\"), never shipped",
                file.display()
            );
        }
    }
    let name = verify::test_key::NAME.as_bytes();
    if let Some(file) = first_holding(files, &[name, &verify::test_key::PUBLIC])? {
        bail!(
            "{} holds the open test key, which only test builds carry",
            file.display()
        );
    }
    Ok(())
}

/// Fails if any of `files` contains the private half of one of `keys`, as raw bytes or as hex in either case. A
/// private half never leaves the machine it is kept on.
pub fn refuse_private_halves(files: &[impl AsRef<Path>], keys: &[OwnerKey]) -> Result<()> {
    for key in keys {
        let hex = Zeroizing::new(verify::to_hex(key.secret()));
        let raw = first_holding(files, &[key.secret()])?;
        let texts = [hex.as_str()];
        let written = first_mention(files, &texts)?.map(|(file, _)| file);
        if let Some(file) = raw.or(written) {
            bail!(
                "{} holds the private half kept in {}; nothing was shipped",
                file.display(),
                key.file()
            );
        }
    }
    Ok(())
}

// The first of `files` containing one of `needles` byte for byte.
fn first_holding<'a, P: AsRef<Path>>(
    files: &'a [P],
    needles: &[&[u8]],
) -> Result<Option<&'a Path>> {
    for file in files {
        let file = file.as_ref();
        let bytes =
            std::fs::read(file).with_context(|| format!("{} unreadable", file.display()))?;
        if needles
            .iter()
            .any(|needle| bytes.windows(needle.len()).any(|window| window == *needle))
        {
            return Ok(Some(file));
        }
    }
    Ok(None)
}

// The first of `files` mentioning one of `texts`, and which text it was.
fn first_mention<'a, P: AsRef<Path>, T: AsRef<str>>(
    files: &'a [P],
    texts: &'a [T],
) -> Result<Option<(&'a Path, &'a str)>> {
    for file in files {
        let file = file.as_ref();
        let bytes =
            std::fs::read(file).with_context(|| format!("{} unreadable", file.display()))?;
        if let Some(text) = texts.iter().find(|text| mentions(&bytes, text.as_ref())) {
            return Ok(Some((file, text.as_ref())));
        }
    }
    Ok(None)
}

// Whether `bytes` contain `text` in any ASCII case, as UTF-8 or UTF-16LE.
fn mentions(bytes: &[u8], text: &str) -> bool {
    let haystack = bytes.to_ascii_lowercase();
    let text = text.to_ascii_lowercase();
    let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    [text.into_bytes(), wide].iter().any(|needle| {
        haystack
            .windows(needle.len())
            .any(|window| window == needle)
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use retrofit_testfolder::TestFolder;

    use super::*;

    #[test]
    fn the_folder_around_the_workspace_is_a_local_path_and_a_drive_root_is_not() {
        let paths = local_paths(Path::new(r"D:\Work\Projects\retrofit"));
        assert!(paths.contains(&r"D:\Work\Projects".to_owned()), "{paths:?}");
        assert!(paths.contains(&"D:/Work/Projects".to_owned()), "{paths:?}");
        let at_root = local_paths(Path::new(r"D:\retrofit"));
        assert!(at_root.contains(&r"D:\retrofit".to_owned()), "{at_root:?}");
        assert!(!at_root.contains(&r"D:\".to_owned()), "{at_root:?}");
    }

    #[test]
    fn a_path_is_found_in_either_encoding_case_and_slash() {
        let paths = with_both_slashes(&[r"C:\Users\Someone".to_owned(), String::new()]);
        assert_eq!(paths, [r"C:\Users\Someone", "C:/Users/Someone"]);
        let wide: Vec<u8> = r"c:\users\someone\x"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        for bytes in [b"at C:/USERS/someone/.cargo".to_vec(), wide] {
            assert!(paths.iter().any(|path| mentions(&bytes, path)));
        }
        assert!(!paths.iter().any(|path| mentions(b"C:\\Users\\Other", path)));
    }

    #[test]
    fn a_file_naming_a_local_path_is_refused_and_a_clean_one_passes() {
        let folder = TestFolder::new("leak");
        let (clean, leaking): (PathBuf, PathBuf) =
            (folder.join("clean.txt"), folder.join("leak.txt"));
        std::fs::write(&clean, "nothing local here\n").expect("a clean file");
        std::fs::write(&leaking, r"built in E:\Builder\Umbrella\x").expect("a leaking file");
        let paths = with_both_slashes(&[r"E:\Builder\Umbrella".to_owned()]);
        let refused = refuse_local_paths(&[&clean, &leaking], &paths).expect_err("refused");
        assert!(refused.to_string().contains("leak.txt"), "{refused}");
        assert!(refuse_local_paths(&[&clean], &paths).is_ok());
    }

    #[test]
    fn a_forced_fault_the_test_feed_and_the_test_key_are_always_refused() {
        let folder = TestFolder::new("build");
        let clean = folder.join("release.dll");
        std::fs::write(&clean, "MZ a release core asking https://example.org/\n")
            .expect("a clean file");
        let keyed = folder.join("keyed.dll");
        let mut bytes = b"MZ ...".to_vec();
        bytes.extend(verify::test_key::PUBLIC);
        std::fs::write(&keyed, bytes).expect("a keyed file");
        let named = folder.join("named.dll");
        std::fs::write(
            &named,
            format!("MZ ... the {} key ...", verify::test_key::NAME),
        )
        .expect("a named file");
        let fed = folder.join("fed.dll");
        std::fs::write(&fed, "MZ ... http://127.0.0.1:8765/ ...").expect("a fed file");

        let refused = refuse_test_builds(&[&clean, &fed]).expect_err("refused");
        assert!(refused.to_string().contains("fed.dll"), "{refused}");
        let faulting = folder.join("faulting.dll");
        std::fs::write(&faulting, "MZ ... forced-fault test build: ...").expect("a faulting file");
        let refused = refuse_test_builds(&[&clean, &faulting]).expect_err("refused");
        assert!(refused.to_string().contains("faulting.dll"), "{refused}");
        for (file, name) in [(&keyed, "keyed.dll"), (&named, "named.dll")] {
            let refused = refuse_test_builds(&[&clean, file]).expect_err("refused");
            assert!(
                refused.to_string().contains(name) && refused.to_string().contains("open test key"),
                "{refused}"
            );
        }
        assert!(refuse_test_builds(&[&clean]).is_ok());
    }

    #[test]
    fn a_private_key_raw_or_in_hex_is_refused() {
        let folder = TestFolder::new("secret");
        let secret = [0x5a; verify::KEY_BYTES];
        let clean = folder.join("clean.dll");
        std::fs::write(&clean, "MZ nothing secret").expect("a clean file");
        let raw = folder.join("raw.dll");
        std::fs::write(&raw, [b"MZ".as_slice(), &secret].concat()).expect("a raw file");
        let hex = folder.join("hex.txt");
        std::fs::write(&hex, verify::to_hex(&secret).to_uppercase()).expect("a hex file");
        let keys = [
            OwnerKey::from_secret("the first", &mut [0x11; verify::KEY_BYTES]),
            OwnerKey::from_secret("the backup", &mut { secret }),
        ];
        for leaking in [&raw, &hex] {
            let refused = refuse_private_halves(&[&clean, leaking], &keys).expect_err("refused");
            assert!(
                refused
                    .to_string()
                    .contains("the private half kept in the backup"),
                "{refused}"
            );
        }
        assert!(refuse_private_halves(&[&clean], &keys).is_ok());
    }
}
