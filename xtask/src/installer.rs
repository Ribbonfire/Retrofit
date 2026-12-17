//! `cargo xtask installer`: builds `dist\Retrofit-<version><tag>-setup.exe`, the one-click setup carrying Retrofit,
//! its default settings and SM-DLL-Injector, and writes its SHA-256 next to it as `<file>.sha256`. The tag is empty
//! for `--release`, `-unbound` with no flag and `-dev` for `--dev`, whose setup also ends in `-for-<tester>`
//! (`Retrofit-<version>-dev-setup-for-<tester>.exe`).
//!
//! SM-DLL-Injector is not in the repository. Its v1.8 release file has to be downloaded once into [`INJECTOR`]
//! (README.md links it), and it is embedded only if its SHA-256 matches the release asset's, pinned below.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};

use retrofit_update::{sha256, test_build};

use crate::keys::OwnerKey;
use crate::leak;
use crate::package::{self, DEFAULT_INI, LICENCES};
use crate::release::{self, Flavor, TARGET};

/// Where the injector's release file goes, relative to the workspace root. Ignored by git.
pub const INJECTOR: &str = r"third_party\sm-dll-injector\v1.8\vcruntime140_1.dll";
const INJECTOR_URL: &str =
    "https://github.com/QuestionableM/SM-DLL-Injector/releases/download/v1.8/vcruntime140_1.dll";
const INJECTOR_SHA256: &str = "ed379e2fe4063a2e183a6240534e684e0fa942cba061783c77be8599f5b03e64";
// The file names build.rs reads from the payload folder.
const PAYLOAD: [&str; 5] = [
    "retrofit.dll",
    "retrofit_core.dll",
    "retrofit.ini",
    LICENCES.0,
    "vcruntime140_1.dll",
];
const BIN: &str = "retrofit-setup";

/// The signed notice a `--dev` setup carries (see `crate::tester::notice`) and the name it was signed for.
pub struct Notice {
    pub name: String,
    pub text: String,
}

#[derive(Debug)]
pub struct Setup {
    exe: PathBuf,
    digest: String,
}

impl Setup {
    pub fn summary(&self) -> String {
        format!("built {}\nSHA-256 {}", self.exe.display(), self.digest)
    }
}

/// Builds the `flavor` setup around `built`, with the default settings and the pinned injector from `root`, plus
/// `notice` for a `--dev` setup. Fails if the result contains any of the private key halves in `kept`.
pub fn installer(
    root: &Path,
    built: &release::Built,
    flavor: Flavor,
    notice: Option<&Notice>,
    kept: &[OwnerKey],
) -> Result<Setup> {
    let injector = checked_injector(&root.join(INJECTOR))?;
    let payload = root.join("target").join("installer-payload");
    stage(
        root,
        built,
        &injector,
        notice.map(|notice| notice.text.as_str()),
        &payload,
    )?;
    build(root, &payload, flavor)?;

    let setup = root
        .join("target")
        .join(TARGET)
        .join("release")
        .join(format!("{BIN}.exe"));
    let dist = root.join("dist");
    std::fs::create_dir_all(&dist).with_context(|| format!("{} not made", dist.display()))?;
    let name = format!(
        "Retrofit-{}{}-setup{}.exe",
        env!("CARGO_PKG_VERSION"),
        flavor.tag(),
        notice.map_or(String::new(), |notice| format!(
            "-for-{}",
            file_safe(&notice.name)
        ))
    );
    let exe = dist.join(&name);
    let digest_file = dist.join(format!("{name}.sha256"));
    // Remove the old digest first, so a failed copy never leaves the previous run's digest next to a new setup.
    if digest_file.exists() {
        std::fs::remove_file(&digest_file)
            .with_context(|| format!("{} not replaced", digest_file.display()))?;
    }
    std::fs::copy(&setup, &exe).with_context(|| format!("{} not written", exe.display()))?;
    // Check the copy in `dist`, not the target folder: another build may overwrite the latter in the meantime.
    let digest = checked(root, &exe, flavor, notice, kept).inspect_err(|_| {
        let _ = std::fs::remove_file(&exe);
    })?;
    std::fs::write(&digest_file, format!("{digest}  {name}\n"))
        .context("the .sha256 file not written")?;
    Ok(Setup { exe, digest })
}

// Returns the SHA-256 of `exe` after checking that it is a `flavor` build, carries `notice` and contains nothing that
// must not ship.
fn checked(
    root: &Path,
    exe: &Path,
    flavor: Flavor,
    notice: Option<&Notice>,
    kept: &[OwnerKey],
) -> Result<String> {
    leak::refuse_local_paths(&[exe], &leak::local_paths(root))?;
    leak::refuse_test_builds(&[exe])?;
    leak::refuse_private_halves(&[exe], kept)?;
    let bytes = std::fs::read(exe).with_context(|| format!("{} unreadable", exe.display()))?;
    // Two build marks: the loader's and the core's, both in the payload.
    release::refuse_other_build(root, flavor, exe, &bytes, 2)?;
    if let Some(notice) = notice {
        ensure!(
            bytes
                .windows(notice.text.len())
                .any(|window| window == notice.text.as_bytes()),
            "{} does not carry the notice it was built with",
            exe.display()
        );
    }
    Ok(sha256::hex_digest(&bytes)?)
}

// Replaces each character Windows forbids in file names with `_`.
fn file_safe(name: &str) -> String {
    name.chars()
        .map(|c| if r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .collect()
}

// Reads the injector and checks it is the v1.8 release asset.
fn checked_injector(path: &Path) -> Result<Vec<u8>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => bail!(
            "SM-DLL-Injector v1.8 is not at {}: download {INJECTOR_URL} there (SHA-256 {INJECTOR_SHA256})",
            path.display()
        ),
        Err(error) => return Err(error).with_context(|| format!("{} unreadable", path.display())),
    };
    let digest = sha256::hex_digest(&bytes)?;
    ensure!(
        digest == INJECTOR_SHA256,
        "{} is not SM-DLL-Injector v1.8's release file: its SHA-256 is {digest}, the release's is {INJECTOR_SHA256}",
        path.display()
    );
    Ok(bytes)
}

// Recreates the payload folder that build.rs embeds, including `notice` when there is one.
fn stage(
    root: &Path,
    built: &release::Built,
    injector: &[u8],
    notice: Option<&str>,
    folder: &Path,
) -> Result<()> {
    if folder.exists() {
        std::fs::remove_dir_all(folder)
            .with_context(|| format!("{} not cleared", folder.display()))?;
    }
    std::fs::create_dir_all(folder).with_context(|| format!("{} not made", folder.display()))?;
    let [
        loader_name,
        core_name,
        ini_name,
        licences_name,
        injector_name,
    ] = PAYLOAD;
    for (dll, name) in [(&built.loader, loader_name), (&built.core, core_name)] {
        std::fs::copy(dll, folder.join(name))
            .with_context(|| format!("{} not copied", dll.display()))?;
    }
    let ini = std::fs::read(root.join(DEFAULT_INI))
        .with_context(|| format!("{DEFAULT_INI} unreadable"))?;
    std::fs::write(folder.join(ini_name), package::windows_line_ends(&ini))
        .with_context(|| format!("{ini_name} not staged"))?;
    std::fs::write(folder.join(licences_name), package::licences(root)?)
        .with_context(|| format!("{licences_name} not staged"))?;
    std::fs::write(folder.join(injector_name), injector).context("the injector not staged")?;
    if let Some(notice) = notice {
        std::fs::write(folder.join(test_build::FILE), notice).context("the notice not staged")?;
    }
    Ok(())
}

// Release-builds the `flavor` setup with `payload` passed to build.rs.
fn build(root: &Path, payload: &Path, flavor: Flavor) -> Result<()> {
    let status = release::cargo_build(root, flavor)?
        .env("RETROFIT_PAYLOAD_DIR", payload)
        .args(["--package", "retrofit_installer", "--bin", BIN])
        .status()
        .context("cargo did not start")?;
    ensure!(
        status.success(),
        "the setup's release build failed ({status})"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;
    use retrofit_update::verify;

    use super::*;

    struct TempDir(TestFolder);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = TestFolder::new(name);
            Self(path)
        }
    }

    #[test]
    fn a_setup_ships_with_both_dlls_of_its_build_its_notice_and_no_private_key() {
        let dir = TempDir::new("checked");
        let (root, exe) = (dir.0.join("root"), dir.0.join("setup.exe"));
        let flavor = Flavor::ReleaseItem(1);
        let notice = Notice {
            name: "Ann".to_owned(),
            text: "made for Ann".to_owned(),
        };
        let secret = [0x3c; verify::KEY_BYTES];
        let kept = [OwnerKey::from_secret("the first", &mut { secret })];
        let dll = |flavor, text: &str| release::stand_in(&root, flavor, text);
        let check = |parts: &[Vec<u8>]| {
            std::fs::write(&exe, parts.concat()).expect("a setup");
            checked(&root, &exe, flavor, Some(&notice), &kept)
        };
        let (loader, core) = (dll(flavor, "loader"), dll(flavor, &notice.text));
        let digest = check(&[loader.clone(), core.clone()]).expect("a whole setup");
        let whole = std::fs::read(&exe).expect("read");
        assert_eq!(digest, sha256::hex_digest(&whole).expect("hashed"));
        for (parts, why) in [
            (vec![core.clone()], "is not the build asked for"),
            (
                vec![dll(Flavor::ReleaseItem(2), "loader"), core.clone()],
                "is not the build asked for",
            ),
            (
                vec![loader.clone(), dll(flavor, "core")],
                "does not carry the notice",
            ),
            (
                vec![loader, core, verify::to_hex(&secret).into_bytes()],
                "the private half kept in the first",
            ),
        ] {
            let refused = check(&parts).expect_err("refused").to_string();
            assert!(refused.contains(why), "{refused}");
        }
    }

    #[test]
    fn a_missing_injector_says_where_to_put_it_and_what_to_download() {
        let dir = TempDir::new("missing");
        let error = checked_injector(&dir.0.join("vcruntime140_1.dll"))
            .expect_err("nothing to read")
            .to_string();
        assert!(error.contains(INJECTOR_URL), "{error}");
        assert!(error.contains(INJECTOR_SHA256), "{error}");
    }

    #[test]
    fn a_file_with_another_digest_is_refused() {
        let dir = TempDir::new("other");
        let file = dir.0.join("vcruntime140_1.dll");
        std::fs::write(&file, b"not the release").expect("a stand-in");
        let error = checked_injector(&file).expect_err("refused").to_string();
        assert!(
            error.contains("is not SM-DLL-Injector v1.8's release file"),
            "{error}"
        );
    }

    #[test]
    fn the_payload_holds_the_files_build_rs_reads_with_a_windows_ini() {
        let dir = TempDir::new("stage");
        let root = dir.0.join("root");
        std::fs::create_dir_all(root.join("package")).expect("a package folder");
        std::fs::write(root.join(DEFAULT_INI), b"a = 1\nb = 2\n").expect("an ini");
        std::fs::write(root.join(LICENCES.1), b"MIT\n").expect("the licences");
        std::fs::write(root.join(package::GPL), b"GPL\n").expect("the licence");
        let built = release::Built {
            loader: dir.0.join("loader.dll"),
            core: dir.0.join("core.dll"),
        };
        std::fs::write(&built.loader, b"loader").expect("a loader");
        std::fs::write(&built.core, b"core").expect("a core");
        let folder = dir.0.join("payload");
        std::fs::create_dir_all(&folder).expect("an old payload");
        std::fs::write(folder.join("stale.dll"), b"old").expect("a stale file");

        stage(&root, &built, b"injector", None, &folder).expect("staged");

        let mut names: Vec<String> = std::fs::read_dir(&folder)
            .expect("listed")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "THIRD_PARTY_NOTICES.txt",
                "retrofit.dll",
                "retrofit.ini",
                "retrofit_core.dll",
                "vcruntime140_1.dll"
            ]
        );
        assert_eq!(
            std::fs::read(folder.join("retrofit_core.dll")).expect("read"),
            b"core"
        );
        assert_eq!(
            std::fs::read(folder.join("retrofit.ini")).expect("read"),
            b"a = 1\r\nb = 2\r\n"
        );
        assert_eq!(
            std::fs::read(folder.join(LICENCES.0)).expect("read"),
            b"MIT\r\n\r\n\r\nGPL\r\n"
        );
        assert_eq!(
            std::fs::read(folder.join("vcruntime140_1.dll")).expect("read"),
            b"injector"
        );

        stage(&root, &built, b"injector", Some("signed notice"), &folder).expect("staged");
        assert_eq!(
            std::fs::read(folder.join(test_build::FILE)).expect("the notice staged"),
            b"signed notice"
        );
        stage(&root, &built, b"injector", None, &folder).expect("staged");
        assert!(
            !folder.join(test_build::FILE).exists(),
            "a setup for no one keeps no notice of the last"
        );
    }

    #[test]
    fn a_setups_file_name_takes_any_tester_name_windows_allows() {
        assert_eq!(file_safe("Тестер"), "Тестер");
        assert_eq!(file_safe(r#"a<b>c:d"e/f\g|h?i*j"#), "a_b_c_d_e_f_g_h_i_j");
    }

    #[test]
    fn the_payload_names_are_the_ones_build_rs_reads() {
        let build_rs = std::fs::read_to_string(
            crate::release::workspace_root().join(r"crates\retrofit_installer\build.rs"),
        )
        .expect("build.rs");
        for name in PAYLOAD {
            assert!(build_rs.contains(&format!("\"{name}\"")), "{name}");
        }
    }
}
