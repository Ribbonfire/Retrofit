//! The maintainer's Ed25519 signing keys.
//!
//! Private halves are files of 64 hex digits kept outside every repository, in `%USERPROFILE%\.vsrcore-keys\` (the
//! folder keeps VSRCore, Retrofit's former name). Public halves are the workspace's `keys\*.pub`, compiled into the
//! builds that verify against them (see `retrofit_update::verify`):
//!
//! - `dev.key`, paired with `dev.pub`, signs the closed test builds.
//! - `release.key` and `release-backup.key`, the two lines of `release.pub`, sign the player builds. If the first is
//!   lost or stolen, the backup takes `release.key`'s place, and the release it signs drops the lost key's line.
//!
//! `cargo xtask keygen` creates the DEV key and `keygen --release` the other two, each exactly once; it never
//! overwrites a key. Signing loads a private half and checks it against the public file, so a stray key never signs.
//! Keys, their raw bytes and their hex text are wiped from memory after use.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::{Signer, SigningKey};
use retrofit_update::verify::{self, KEY_BYTES, Purpose};
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
};
use zeroize::{Zeroize, Zeroizing};

const PRIVATE_FOLDER: &str = ".vsrcore-keys";

/// Which key set: the DEV keys or the release keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owners {
    Dev,
    Release,
}

impl Owners {
    /// The public key file, relative to the workspace root.
    pub const fn public_file(self) -> &'static str {
        match self {
            Self::Dev => r"keys\dev.pub",
            Self::Release => r"keys\release.pub",
        }
    }

    // The private key files `keygen` creates; the first one is the one that signs.
    const fn private_files(self) -> &'static [&'static str] {
        match self {
            Self::Dev => &["dev.key"],
            Self::Release => &["release.key", "release-backup.key"],
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Dev => "DEV",
            Self::Release => "release",
        }
    }
}

/// The folder holding the private halves, in the user's profile and outside every repository.
pub fn private_folder() -> Result<PathBuf> {
    let profile = std::env::var_os("USERPROFILE").context("USERPROFILE is not set")?;
    Ok(PathBuf::from(profile).join(PRIVATE_FOLDER))
}

/// Creates the `owners` key set: private halves in `folder`, public halves one per line in `root`'s public file.
/// Refuses if any of these already exists, so a key in use is never replaced.
pub fn keygen(root: &Path, folder: &Path, owners: Owners) -> Result<String> {
    let public = root.join(owners.public_file());
    let private: Vec<PathBuf> = owners
        .private_files()
        .iter()
        .map(|file| folder.join(file))
        .collect();
    let made_once = "a key is made once (the builds out there check against it)";
    for file in &private {
        ensure!(
            !file.exists(),
            "{} exists: {made_once}; with no key in {} an earlier keygen was cut short and no build carries this one: \
             move it away first",
            file.display(),
            public.display()
        );
    }
    ensure!(
        public_keys(&public)?.is_empty(),
        "{} holds a key: {made_once}",
        public.display()
    );
    let mut lines = String::new();
    for (file, name) in private.iter().zip(owners.private_files()) {
        let key = OwnerKey::random(name)?;
        let secret = Zeroizing::new(verify::to_hex(key.secret()));
        write(
            file,
            &secret,
            OpenOptions::new().write(true).create_new(true),
        )?;
        lines += &key.public_hex();
        lines.push('\n');
    }
    write(
        &public,
        &lines,
        OpenOptions::new().write(true).create(true).truncate(true),
    )?;
    let private: Vec<String> = private
        .iter()
        .map(|file| file.display().to_string())
        .collect();
    Ok(format!(
        "made the {} key: private {} ({}), public {}",
        owners.name(),
        private.join(" and "),
        match owners {
            Owners::Dev => "keep a copy off this PC",
            Owners::Release => "copy both off this PC, then keep the backup there alone",
        },
        public.display()
    ))
}

// The public halves in `file`, as lowercase hex. A missing file holds none.
fn public_keys(file: &Path) -> Result<Vec<String>> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error).with_context(|| format!("{} unreadable", file.display())),
    };
    Ok(text
        .lines()
        .map(|line| line.trim().to_ascii_lowercase())
        .filter(|line| !line.is_empty())
        .collect())
}

fn make_folder_of(file: &Path) -> Result<()> {
    let folder = file.parent().context("a key file with no folder")?;
    std::fs::create_dir_all(folder).with_context(|| format!("{} not made", folder.display()))
}

/// Reads the `owners` public file under `root` the same way the builds that embed it do.
pub fn public_halves(root: &Path, owners: Owners) -> Result<verify::Keys> {
    let file = root.join(owners.public_file());
    let mut halves = [None; verify::MOST_KEYS];
    let lines = public_keys(&file)?;
    ensure!(
        lines.len() <= halves.len(),
        "{} holds more keys than a build carries",
        file.display()
    );
    for (half, line) in halves.iter_mut().zip(lines) {
        let key = verify::from_hex(line.as_bytes());
        *half = Some(key.with_context(|| format!("{}: not 64 hex digits", file.display()))?);
    }
    Ok(halves)
}

/// Every private half in `folder`, of either key set, so the leak checks can make sure none ships.
pub fn kept(folder: &Path) -> Result<Vec<OwnerKey>> {
    [Owners::Dev, Owners::Release]
        .into_iter()
        .flat_map(Owners::private_files)
        .filter(|file| folder.join(file).exists())
        .map(|file| OwnerKey::read(folder, file))
        .collect()
}

// Writes `text` to `path` opened with `options`, and syncs it to disk.
fn write(path: &Path, text: &str, options: &OpenOptions) -> Result<()> {
    make_folder_of(path)?;
    let mut file = options
        .open(path)
        .with_context(|| format!("{} not made", path.display()))?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .with_context(|| format!("{} not written", path.display()))
}

/// A private signing key loaded for one task. It wipes itself on drop (ed25519-dalek's `zeroize` feature).
pub struct OwnerKey {
    file: &'static str,
    key: SigningKey,
}

impl OwnerKey {
    fn random(file: &'static str) -> Result<Self> {
        let mut secret = [0u8; KEY_BYTES];
        // SAFETY: `secret` holds KEY_BYTES bytes; the system-preferred RNG needs no algorithm handle.
        let status = unsafe {
            BCryptGenRandom(
                std::ptr::null_mut(),
                secret.as_mut_ptr(),
                KEY_BYTES as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        ensure!(
            status >= 0,
            "BCryptGenRandom failed with NTSTATUS {:#010x}",
            status as u32
        );
        Ok(Self::from_secret(file, &mut secret))
    }

    /// Builds a key from `secret` and wipes `secret` afterwards. `file` names where the key is kept.
    pub fn from_secret(file: &'static str, secret: &mut [u8; KEY_BYTES]) -> Self {
        let key = Self {
            file,
            key: SigningKey::from_bytes(secret),
        };
        secret.zeroize();
        key
    }

    /// Loads the private half that signs `owners` builds from `folder` and checks that `root`'s public file holds its
    /// pair.
    pub fn load(root: &Path, folder: &Path, owners: Owners) -> Result<Self> {
        let file = owners.private_files()[0];
        let key = Self::read(folder, file).with_context(|| {
            format!(
                "nothing signs {} builds (`cargo xtask keygen{}` makes the key once)",
                owners.name(),
                match owners {
                    Owners::Dev => "",
                    Owners::Release => " --release",
                }
            )
        })?;
        let private = folder.join(file);
        let public = root.join(owners.public_file());
        ensure!(
            public_keys(&public)?.contains(&key.public_hex()),
            "{} has no pair in {}: the builds would refuse what it signs",
            private.display(),
            public.display()
        );
        Ok(key)
    }

    fn read(folder: &Path, file: &'static str) -> Result<Self> {
        let path = folder.join(file);
        let text = std::fs::read_to_string(&path);
        let text = Zeroizing::new(text.with_context(|| format!("{} unreadable", path.display()))?);
        let Some(mut secret) = verify::from_hex::<KEY_BYTES>(text.trim().as_bytes()) else {
            bail!("{} is not 64 hex digits", path.display());
        };
        Ok(Self::from_secret(file, &mut secret))
    }

    /// The file name the private half is kept under.
    pub fn file(&self) -> &'static str {
        self.file
    }

    /// Signs `file` for `purpose` and returns the signature file's text.
    pub fn sign(&self, purpose: Purpose, file: &[u8]) -> String {
        verify::to_hex(&self.key.sign(&purpose.message(file)).to_bytes())
    }

    /// The private half, for the leak check that keeps it out of everything that ships.
    pub fn secret(&self) -> &[u8; KEY_BYTES] {
        self.key.as_bytes()
    }

    fn public_hex(&self) -> String {
        verify::to_hex(&self.key.verifying_key().to_bytes())
    }
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    const BOTH: [Owners; 2] = [Owners::Dev, Owners::Release];

    // A workspace root with no keys yet, and a folder for the private halves.
    struct Folders {
        root: PathBuf,
        private: PathBuf,
        _dir: TestFolder,
    }

    impl Folders {
        fn new(name: &str) -> Self {
            let dir = TestFolder::new(name);
            Self {
                root: dir.join("root"),
                private: dir.join("keys"),
                _dir: dir,
            }
        }

        fn make(&self, owners: Owners) -> Result<String> {
            keygen(&self.root, &self.private, owners)
        }

        fn load(&self, owners: Owners) -> Result<OwnerKey> {
            OwnerKey::load(&self.root, &self.private, owners)
        }

        fn refused(&self, owners: Owners) -> String {
            format!("{:#}", self.load(owners).err().expect("refused"))
        }

        fn public(&self, owners: Owners) -> PathBuf {
            self.root.join(owners.public_file())
        }
    }

    #[test]
    fn each_made_key_signs_what_its_own_public_half_alone_verifies() {
        let message = b"product retrofit\r\n";
        for owners in BOTH {
            let folders = Folders::new("made");
            folders.make(owners).expect("made");
            let public = std::fs::read_to_string(folders.public(owners)).expect("the public file");
            let public: Vec<_> = verify::keys(&public).into_iter().flatten().collect();
            assert_eq!(public.len(), owners.private_files().len());
            // The release backup signs once it has been copied over the first key.
            let signs = folders.private.join(owners.private_files()[0]);
            for (index, file) in owners.private_files().iter().enumerate() {
                if index > 0 {
                    std::fs::copy(folders.private.join(file), &signs).expect("in its place");
                }
                let key = folders.load(owners).expect("loaded");
                let signature = key.sign(Purpose::Manifest, message);
                let verified: Vec<bool> = public
                    .iter()
                    .map(|public| {
                        verify::signed_by(
                            public,
                            "x",
                            Purpose::Manifest,
                            "x",
                            message,
                            signature.as_bytes(),
                        )
                        .is_ok()
                    })
                    .collect();
                let expected: Vec<bool> = (0..public.len()).map(|other| other == index).collect();
                assert_eq!(verified, expected, "{file}");
            }
        }
    }

    #[test]
    fn a_key_is_never_made_over_one() {
        for owners in BOTH {
            let folders = Folders::new("twice");
            folders.make(owners).expect("made");
            let mut files: Vec<PathBuf> = owners
                .private_files()
                .iter()
                .map(|file| folders.private.join(file))
                .collect();
            files.push(folders.public(owners));
            let read = || {
                files
                    .iter()
                    .map(|file| std::fs::read(file).expect("read"))
                    .collect::<Vec<_>>()
            };
            let before = read();
            let refused = || folders.make(owners).expect_err("refused").to_string();
            assert!(refused().contains("a key is made once"));
            assert_eq!(read(), before);
            // With the private halves gone, the public file still protects the builds already released.
            std::fs::remove_dir_all(&folders.private).expect("lost");
            assert!(refused().contains("holds a key"));
            assert!(!folders.private.exists());
        }
    }

    #[test]
    fn a_keygen_cut_before_its_public_file_says_what_to_do() {
        let folders = Folders::new("cut");
        std::fs::create_dir_all(&folders.private).expect("its folder");
        let left = folders.private.join(Owners::Release.private_files()[0]);
        std::fs::write(&left, "11".repeat(KEY_BYTES)).expect("a key left behind");
        let refused = folders
            .make(Owners::Release)
            .expect_err("refused")
            .to_string();
        assert!(refused.contains("move it away first"), "{refused}");
        std::fs::remove_file(&left).expect("moved away");
        assert!(folders.make(Owners::Release).is_ok());
    }

    #[test]
    fn every_private_half_is_known_and_the_public_ones_are_read_as_a_build_reads_them() {
        let folders = Folders::new("kept");
        assert!(kept(&folders.private).expect("read").is_empty());
        for owners in BOTH {
            assert_eq!(
                public_halves(&folders.root, owners).expect("read"),
                [None, None]
            );
            folders.make(owners).expect("made");
            let text = std::fs::read_to_string(folders.public(owners)).expect("the public file");
            assert_eq!(
                public_halves(&folders.root, owners).expect("read"),
                verify::keys(&text)
            );
        }
        let kept = kept(&folders.private).expect("read");
        let files: Vec<&str> = kept.iter().map(OwnerKey::file).collect();
        assert_eq!(files, BOTH.map(Owners::private_files).concat());
    }

    #[test]
    fn an_empty_public_file_is_no_key_yet() {
        let folders = Folders::new("empty");
        let public = folders.public(Owners::Release);
        make_folder_of(&public).expect("its folder");
        std::fs::write(&public, "").expect("an empty file");
        assert!(folders.refused(Owners::Release).contains("unreadable"));
        folders.make(Owners::Release).expect("made");
        assert!(folders.load(Owners::Release).is_ok());
    }

    #[test]
    fn a_private_half_with_no_pair_in_the_public_file_never_signs() {
        let folders = Folders::new("stray");
        folders.make(Owners::Dev).expect("made");
        let private = folders.private.join(Owners::Dev.private_files()[0]);
        std::fs::write(&private, "11".repeat(KEY_BYTES)).expect("a stray key");
        assert!(folders.refused(Owners::Dev).contains("has no pair in"));
        std::fs::write(&private, "not hex").expect("a broken key");
        assert!(
            folders
                .refused(Owners::Dev)
                .contains("is not 64 hex digits")
        );
    }
}
