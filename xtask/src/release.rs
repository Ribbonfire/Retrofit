//! Release builds of Retrofit's two DLLs, the loader `retrofit.dll` and the core `retrofit_core.dll`. The setup is
//! built by `installer` on top of this.
//!
//! Builds run with the same cargo that runs this task, from the workspace root so that `.cargo/config.toml` (target,
//! static CRT, `/PDBALTPATH`) applies, and with this machine's home folders remapped out of the binaries.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, ensure};
use retrofit_update::build_mark;

use crate::keys::{self, Owners};
use crate::leak;

/// The build target `.cargo/config.toml` sets, which puts the DLLs under `target\<triple>\release`.
pub const TARGET: &str = "x86_64-pc-windows-msvc";
// Package name (under `crates\`) and output file of each DLL.
const LOADER: (&str, &str) = ("retrofit_loader", "retrofit.dll");
const CORE: (&str, &str) = ("retrofit", "retrofit_core.dll");

/// The closed DEV Workshop item.
pub const DEV_ITEM: u64 = 3_848_801_747;

/// The variable `retrofit_update::workshop` reads the item's id from at compile time.
const ITEM_VARIABLE: &str = "RETROFIT_WORKSHOP_ITEM";

/// Which Workshop item and signing keys a build is bound to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavor {
    /// Bound to no Workshop item, for local testing.
    Plain,
    /// Bound to the closed DEV Workshop item with this id. Manifests and the tester binding are checked against the
    /// maintainer's DEV key (`keys\dev.pub`).
    DevItem(u64),
    /// The player build: bound to the public Workshop item with this id, with manifests checked against the release
    /// keys (`keys\release.pub`).
    ReleaseItem(u64),
}

impl Flavor {
    pub fn carries_dev_key(self) -> bool {
        matches!(self, Self::DevItem(_))
    }

    /// The key set the build verifies against, and so also the one that signs for it.
    pub fn owners(self) -> Owners {
        if self.carries_dev_key() {
            Owners::Dev
        } else {
            Owners::Release
        }
    }

    /// The Workshop item the build is bound to.
    pub fn item(self) -> Option<u64> {
        match self {
            Self::Plain => None,
            Self::DevItem(item) | Self::ReleaseItem(item) => Some(item),
        }
    }

    /// The suffix for file names made from this build, so a non-release file is never mistaken for a release.
    pub fn tag(self) -> &'static str {
        match self {
            Self::Plain => "-unbound",
            Self::DevItem(_) => "-dev",
            Self::ReleaseItem(_) => "",
        }
    }

    // Sets the item id and key feature on a cargo build. The id comes only from here, never from the caller's
    // environment.
    fn apply(self, command: &mut Command) {
        command.env_remove(ITEM_VARIABLE);
        if let Some(item) = self.item() {
            command.env(ITEM_VARIABLE, item.to_string());
        }
        if self.carries_dev_key() {
            command.args(["--features", "retrofit_update/dev-key"]);
        }
    }
}

/// The two DLLs a release is made of.
#[derive(Debug)]
pub struct Built {
    pub loader: PathBuf,
    pub core: PathBuf,
}

pub fn workspace_root() -> PathBuf {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    xtask
        .parent()
        .expect("xtask sits one folder below the workspace root")
        .to_path_buf()
}

/// Builds the loader and the core of `flavor` in release with the lock file as committed, and returns their paths.
pub fn build(flavor: Flavor) -> Result<Built> {
    let root = workspace_root();
    let status = cargo_build(&root, flavor)?
        .args(["--package", LOADER.0, "--package", CORE.0])
        .args(core_features(flavor))
        .status()
        .context("cargo did not start")?;
    ensure!(status.success(), "the release build failed ({status})");
    let built = built_in(&root);
    for dll in [&built.loader, &built.core] {
        ensure!(dll.is_file(), "the build left no {}", dll.display());
    }
    // Every task that ships or deploys goes through here, so a test feature left on stops all of them.
    leak::refuse_test_builds(&[&built.loader, &built.core])?;
    Ok(built)
}

/// Fails unless `bytes`, the contents of `file`, hold exactly `builds` build marks and each matches `flavor` under the
/// keys in `root`. All flavours share one target folder, so a concurrent build may have left its own DLLs there, and a
/// core bound to another item would not run for this item's players.
pub fn refuse_other_build(
    root: &Path,
    flavor: Flavor,
    file: &Path,
    bytes: &[u8],
    builds: usize,
) -> Result<()> {
    let asked = build_mark::of(flavor.item(), &keys::public_halves(root, flavor.owners())?);
    let found: Vec<&[u8]> = bytes
        .windows(build_mark::BYTES)
        .filter(|mark| mark.starts_with(&build_mark::LABEL))
        .collect();
    ensure!(
        found.len() == builds && found.iter().all(|mark| *mark == asked),
        "{} is not the build asked for: its Workshop item or its keys are another's; build again with no other build \
         running",
        file.display()
    );
    Ok(())
}

// The core's own key feature, alongside `retrofit_update`'s (see `Flavor::apply`). The core gates its key-dependent
// code and tests on it, so a DEV core is built the same way `cargo test -p retrofit --features test-key` tests it.
fn core_features(flavor: Flavor) -> &'static [&'static str] {
    if flavor.carries_dev_key() {
        &["--features", "retrofit/dev-key"]
    } else {
        &[]
    }
}

fn built_in(root: &Path) -> Built {
    let dir = root.join("target").join(TARGET).join("release");
    Built {
        loader: dir.join(LOADER.1),
        core: dir.join(CORE.1),
    }
}

/// Prepares `cargo build --release --locked` of `flavor` for [`TARGET`] into `root`'s target folder. The caller adds
/// the packages.
pub fn cargo_build(root: &Path, flavor: Flavor) -> Result<Command> {
    // cargo sets CARGO for the programs it runs, so the release is built by the same toolchain as this task.
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    let target_flags = format!(
        "CARGO_TARGET_{}_RUSTFLAGS",
        TARGET.to_uppercase().replace('-', "_")
    );
    // Each of these would either override the remapping flags below or redirect the output, leaving an older build
    // where the tasks look for it.
    for variable in [
        "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
        "CARGO_BUILD_RUSTFLAGS",
        &target_flags,
        "CARGO_TARGET_DIR",
        "CARGO_BUILD_TARGET_DIR",
        "CARGO_BUILD_TARGET",
    ] {
        command.env_remove(variable);
    }
    command
        .current_dir(root)
        .args(["build", "--release", "--locked", "--target", TARGET])
        .arg("--target-dir")
        .arg(root.join("target"))
        .args(["--config", &remapped_rustflags(&home_folders())?]);
    flavor.apply(&mut command);
    Ok(command)
}

// Folders that would leak this machine's paths into panic messages: the user profile, which holds the crate and
// standard library sources (generic code from std and anyhow is compiled in with its source paths), plus CARGO_HOME
// and RUSTUP_HOME wherever they point. Passed as a config value so the flags add to the cargo config's own.
fn home_folders() -> Vec<PathBuf> {
    ["USERPROFILE", "CARGO_HOME", "RUSTUP_HOME"]
        .into_iter()
        .filter_map(std::env::var_os)
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
        .collect()
}

fn remapped_rustflags(folders: &[PathBuf]) -> Result<String> {
    let mut flags = Vec::new();
    for folder in folders {
        let folder = folder
            .to_str()
            .context("a home folder that is not Unicode")?;
        // A TOML literal string cannot hold its own quote.
        ensure!(!folder.contains('\''), "{folder} holds a quote");
        flags.push(format!("'--remap-path-prefix={folder}=~'"));
    }
    Ok(format!("target.{TARGET}.rustflags=[{}]", flags.join(", ")))
}

/// A fake DLL with the build mark of `flavor` under `root`, plus `text`.
#[cfg(test)]
pub fn stand_in(root: &Path, flavor: Flavor, text: &str) -> Vec<u8> {
    let keys = keys::public_halves(root, flavor.owners()).expect("the public keys");
    [
        b"MZ ".as_slice(),
        text.as_bytes(),
        &build_mark::of(flavor.item(), &keys),
    ]
    .concat()
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    #[test]
    fn only_the_build_asked_for_is_shipped() {
        let root = TestFolder::new("builds");
        for owners in [Owners::Dev, Owners::Release] {
            keys::keygen(&root, &root.join("private"), owners).expect("keys");
        }
        let flavors = [
            Flavor::Plain,
            Flavor::DevItem(7),
            Flavor::ReleaseItem(7),
            Flavor::ReleaseItem(8),
        ];
        let refused = |flavor, bytes: &[u8], builds| {
            refuse_other_build(&root, flavor, Path::new("a.dll"), bytes, builds).is_err()
        };
        for built in flavors {
            let dll = stand_in(&root, built, "a core");
            for asked in flavors {
                assert_eq!(
                    refused(asked, &dll, 1),
                    asked != built,
                    "{asked:?} {built:?}"
                );
            }
            let other = stand_in(&root, Flavor::DevItem(9), "a loader");
            assert!(!refused(built, &[dll.clone(), dll.clone()].concat(), 2));
            assert!(refused(built, &[dll.clone(), other].concat(), 2));
            assert!(refused(built, &dll, 2));
        }
        assert!(refused(Flavor::Plain, b"MZ nothing to read", 1));
    }

    #[test]
    fn the_target_is_the_one_the_cargo_config_builds_for() {
        let config = std::fs::read_to_string(workspace_root().join(".cargo").join("config.toml"))
            .expect("the workspace's cargo config");
        assert!(
            config.contains(&format!("target = \"{TARGET}\"")),
            "{config}"
        );
    }

    #[test]
    fn a_build_carries_the_item_and_the_key_of_its_flavour() {
        let item_of = |command: &Command| {
            command
                .get_envs()
                .find(|(name, _)| *name == ITEM_VARIABLE)
                .map(|(_, value)| value.map(|value| value.to_owned()))
        };
        // An id in the caller's environment must not reach a plain build.
        let mut plain = Command::new("cargo");
        plain.env(ITEM_VARIABLE, "1");
        Flavor::Plain.apply(&mut plain);
        assert_eq!(item_of(&plain), Some(None));
        assert_eq!(plain.get_args().count(), 0);
        assert!(!Flavor::Plain.carries_dev_key());
        assert_eq!(Flavor::Plain.tag(), "-unbound");

        let release = Flavor::ReleaseItem(3_800_000_002);
        let mut build = Command::new("cargo");
        release.apply(&mut build);
        assert_eq!(item_of(&build), Some(Some("3800000002".into())));
        assert_eq!(build.get_args().count(), 0);
        assert!(!release.carries_dev_key() && core_features(release).is_empty());
        assert_eq!(release.tag(), "");

        let dev = Flavor::DevItem(3_800_000_001);
        let mut build = Command::new("cargo");
        dev.apply(&mut build);
        assert_eq!(item_of(&build), Some(Some("3800000001".into())));
        assert_eq!(
            build.get_args().collect::<Vec<_>>(),
            ["--features", "retrofit_update/dev-key"]
        );
        assert!(dev.carries_dev_key());
        assert_eq!(dev.tag(), "-dev");
        assert_eq!(core_features(dev), ["--features", "retrofit/dev-key"]);
        assert!(core_features(Flavor::Plain).is_empty());
        let manifest =
            std::fs::read_to_string(workspace_root().join(r"crates\retrofit\Cargo.toml"))
                .expect("the core's manifest");
        assert!(
            manifest.contains("dev-key = [\"retrofit_update/dev-key\"]"),
            "{manifest}"
        );
    }

    #[test]
    fn the_dlls_lie_under_the_target_triple() {
        let built = built_in(Path::new(r"D:\ws"));
        assert_eq!(
            built.loader,
            PathBuf::from(r"D:\ws\target\x86_64-pc-windows-msvc\release\retrofit.dll")
        );
        assert_eq!(
            built.core,
            PathBuf::from(r"D:\ws\target\x86_64-pc-windows-msvc\release\retrofit_core.dll")
        );
    }

    #[test]
    fn each_home_folder_is_remapped_in_a_config_value_cargo_reads() {
        let flags = remapped_rustflags(&[
            PathBuf::from(r"C:\Users\someone"),
            PathBuf::from(r"D:\cargo"),
        ])
        .expect("flags");
        assert_eq!(
            flags,
            "target.x86_64-pc-windows-msvc.rustflags=['--remap-path-prefix=C:\\Users\\someone=~', \
             '--remap-path-prefix=D:\\cargo=~']"
        );
        assert!(remapped_rustflags(&[PathBuf::from(r"C:\it's")]).is_err());
    }

    #[test]
    fn each_dll_is_its_packages_library() {
        for (package, file) in [LOADER, CORE] {
            let manifest = workspace_root()
                .join("crates")
                .join(package)
                .join("Cargo.toml");
            let text = std::fs::read_to_string(&manifest).expect("the package's manifest");
            let library = file.trim_end_matches(".dll");
            assert!(
                text.contains(&format!("name = \"{package}\""))
                    && text.contains(&format!("name = \"{library}\"")),
                "{}",
                manifest.display()
            );
        }
    }
}
