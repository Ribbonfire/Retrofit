//! `cargo xtask workshop`: stages a Workshop item's content in `dist\workshop\`, ready to upload by hand.
//! `--release <item>` stages the public item, `--dev <item> --access <tester list>` the closed DEV item:
//!
//! ```text
//! description.json             read by the game and the Mod Tool: name, type, item id
//! retrofit-update.txt           the core's manifest, read by the core's item check and its updater
//! retrofit-update.txt.ed25519   the manifest's signature under the key set for that item's builds
//! retrofit_core-<version>.dll   the core
//! THIRD_PARTY_NOTICES.txt       third-party licence notices for the core
//! retrofit-access.txt           DEV item only: who may run its builds (see `crate::access`), issued at staging
//! retrofit-access.txt.ed25519   its signature under the same key
//! ```
//!
//! The folder is recreated each time so nothing else ships with it, in particular no `Cache\` compiled by the game.
//! The preview image and page text are set on Steam.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use retrofit_update::access::{self, Access};
use retrofit_update::manifest::{self, Manifest};
use retrofit_update::version::Version;
use retrofit_update::{abi, layout, verify};

use crate::keys::OwnerKey;
use crate::leak;
use crate::modules;
use crate::package::{self, LICENCES};
use crate::release::{self, Flavor};

const TYPE: &str = "Blocks and Parts";
/// The game's content version as the Mod Tool writes it, not a build counter. 2 is the Scrap Mechanic 1.0 content; a
/// higher value makes the game refuse the item as made for a later game version.
const CONTENT_VERSION: u32 = 2;
const DESCRIPTION_FILE: &str = "description.json";

// The description.json fields of an item. The game identifies it by `local_id`, which must stay the same in every
// build.
struct About {
    name: &'static str,
    description: &'static str,
    local_id: &'static str,
}

const RELEASE: About = About {
    name: "Project Retrofit",
    description: "Updates for Retrofit. Its setup installs the mod: see the item's page.",
    local_id: "901931b4-6f5d-45f8-a317-c528bec905c2",
};
const DEV: About = About {
    name: "Project Retrofit [DEV]",
    description: "Closed test builds of Retrofit, not for general use.",
    local_id: "09d9bd4d-e32c-4d44-86b0-df86b650435b",
};

#[derive(Debug)]
pub struct Staged {
    folder: PathBuf,
    name: &'static str,
    item: u64,
    version: Version,
    files: usize,
    bytes: u64,
}

impl Staged {
    pub fn summary(&self) -> String {
        // A core only installs an item version above its own, so a rebuild staged under the same version never reaches
        // players who already have that version.
        format!(
            "staged {} for the Workshop item {}, {} ({} files, {} bytes)\nplayers already on {} keep their core: a \
             rebuild reaches them only under a higher version\npublishing it is the maintainer's step",
            self.folder.display(),
            self.item,
            self.name,
            self.files,
            self.bytes,
            self.version
        )
    }
}

/// Signs the file at the given path and returns the signature file's text.
pub type SignFile<'a> = Box<dyn FnOnce(&Path) -> Result<String> + 'a>;

/// Signs the item's manifest and, for the DEV item, its access list.
pub struct Signer<'a> {
    pub manifest: SignFile<'a>,
    /// DEV item only.
    pub access: Option<(&'a Access, SignFile<'a>)>,
    /// The maintainer's private key halves, none of which may appear in a staged file.
    pub kept: &'a [OwnerKey],
}

/// Stages the content of the item `flavor` is bound to from `built`, a build of that flavour, under `root`. `signer`
/// signs the manifest and the DEV item's access list.
pub fn stage(
    root: &Path,
    built: &release::Built,
    flavor: Flavor,
    signer: Signer<'_>,
) -> Result<Staged> {
    let item = flavor
        .item()
        .context("a build with no Workshop item has nothing to stage")?;
    ensure!(
        signer.access.is_some() == flavor.carries_dev_key(),
        "the DEV item, and it alone, carries an access list"
    );
    if let Some((list, _)) = &signer.access {
        ensure!(
            list.item == item,
            "the access list is item {}'s, not {item}'s",
            list.item
        );
    }
    let about = if flavor.carries_dev_key() {
        &DEV
    } else {
        &RELEASE
    };
    let version = modules::version();
    let core = std::fs::read(&built.core)
        .with_context(|| format!("{} unreadable", built.core.display()))?;
    ensure!(
        core.len() as u64 <= layout::MOST_CORE_BYTES,
        "{} is {} bytes, over the {} a core takes from an item",
        built.core.display(),
        core.len(),
        layout::MOST_CORE_BYTES
    );
    release::refuse_other_build(root, flavor, &built.core, &core, 1)?;

    let folder = root
        .join("dist")
        .join("workshop")
        .join(format!("Retrofit-{version}{}", flavor.tag()));
    if folder.exists() {
        std::fs::remove_dir_all(&folder)
            .with_context(|| format!("{} not cleared", folder.display()))?;
    }
    std::fs::create_dir_all(&folder).with_context(|| format!("{} not made", folder.display()))?;
    // A failed staging must not leave a folder that looks ready to upload.
    let description = description(about, item);
    let (files, bytes) =
        fill(&folder, root, version, &core, &description, signer).inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&folder);
        })?;
    Ok(Staged {
        folder,
        name: about.name,
        item,
        version,
        files,
        bytes,
    })
}

// Writes the item's files into `folder`, signs the manifest and access list, and returns the file count and total size.
fn fill(
    folder: &Path,
    root: &Path,
    version: Version,
    core: &[u8],
    description: &str,
    signer: Signer<'_>,
) -> Result<(usize, u64)> {
    let written = Manifest::of_core(version, abi::ABI, core)?;
    let mut files = Vec::new();
    let mut write = |name: &str, bytes: &[u8]| {
        let path = folder.join(name);
        std::fs::write(&path, bytes).with_context(|| format!("{} not written", path.display()))?;
        files.push(path.clone());
        Ok::<_, anyhow::Error>(path)
    };
    write(&written.asset, core)?;
    write(DESCRIPTION_FILE, description.as_bytes())?;
    write(LICENCES.0, &package::licences(root)?)?;
    let mut signed = vec![(
        manifest::FILE,
        written.to_text(),
        verify::FILE,
        signer.manifest,
    )];
    if let Some((list, sign)) = signer.access {
        signed.push((access::FILE, list.to_text(), access::SIGNATURE_FILE, sign));
    }
    for (name, text, signature_name, sign) in signed {
        let signature = sign(&write(name, text.as_bytes())?)?;
        ensure!(
            verify::from_hex::<{ verify::SIGNATURE_BYTES }>(signature.as_bytes()).is_some(),
            "{signature_name} is not an Ed25519 signature: {signature:?}"
        );
        write(signature_name, signature.as_bytes())?;
    }

    leak::refuse_local_paths(&files, &leak::local_paths(root))?;
    leak::refuse_test_builds(&files)?;
    leak::refuse_private_halves(&files, signer.kept)?;
    let mut bytes = 0;
    for file in &files {
        bytes += std::fs::metadata(file)
            .with_context(|| format!("{} unreadable", file.display()))?
            .len();
    }
    Ok((files.len(), bytes))
}

// The item's description.json, with the same keys the Mod Tool writes.
fn description(about: &About, item: u64) -> String {
    let About {
        name,
        description,
        local_id,
    } = about;
    format!(
        "{{\n\t\"allow_add_mods\": true,\n\t\"custom_icons\": false,\n\t\"description\": \"{description}\",\n\t\
         \"fileId\": {item},\n\t\"localId\": \"{local_id}\",\n\t\"name\": \"{name}\",\n\t\"type\": \"{TYPE}\",\n\t\
         \"version\": {CONTENT_VERSION}\n}}\n"
    )
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    const ITEM: u64 = 3_800_000_001;
    // Any 64 bytes in hex: staging only checks the signature's form; the core checks what it signs.
    const SIGNATURE: &str = "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";
    const PUBLIC: Flavor = Flavor::ReleaseItem(ITEM);
    const CLOSED: Flavor = Flavor::DevItem(ITEM);

    fn signing(signature: &'static str) -> Signer<'static> {
        Signer {
            manifest: Box::new(move |_| Ok(signature.to_owned())),
            access: None,
            kept: &[],
        }
    }

    fn list() -> Access {
        Access::new(ITEM, 1_764_518_400, vec![76_561_198_000_000_001]).expect("a list")
    }

    /// A workspace root in the temp folder with a built core, removed on drop.
    struct Workspace {
        dir: TestFolder,
        built: release::Built,
    }

    impl Workspace {
        // `core` is the text inside a fake core built as `flavor`.
        fn new(name: &str, flavor: Flavor, core: &str) -> Self {
            let dir = TestFolder::new(name);
            let root = dir.join("umbrella").join("root");
            std::fs::create_dir_all(&root).expect("a temp root");
            let built = release::Built {
                loader: root.join("retrofit.dll"),
                core: root.join("retrofit_core.dll"),
            };
            std::fs::write(&built.core, release::stand_in(&root, flavor, core)).expect("a core");
            std::fs::write(root.join(LICENCES.1), b"MIT\n").expect("the licences");
            std::fs::write(root.join(package::GPL), b"GPL\n").expect("the licence");
            Self { dir, built }
        }

        fn root(&self) -> PathBuf {
            self.dir.join("umbrella").join("root")
        }

        fn staged(&self, tag: &str) -> PathBuf {
            let name = format!("Retrofit-{}{tag}", env!("CARGO_PKG_VERSION"));
            self.root().join("dist").join("workshop").join(name)
        }

        fn stage(&self, flavor: Flavor, signer: Signer<'_>) -> Result<Staged> {
            stage(&self.root(), &self.built, flavor, signer)
        }

        // The error from staging the public item with this core under `signature`.
        fn refused(&self, signature: &'static str) -> String {
            let staged = self.stage(Flavor::ReleaseItem(ITEM), signing(signature));
            assert!(
                !self.staged("").exists(),
                "nothing that looks ready is left"
            );
            staged.expect_err("refused").to_string()
        }
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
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
        names
    }

    #[test]
    fn the_dev_item_holds_the_core_its_signed_manifest_and_list_and_the_mod_tool_description() {
        let workspace = Workspace::new("staged", CLOSED, "a core");
        std::fs::create_dir_all(workspace.staged("-dev").join("Cache")).expect("an old Cache");
        let (mut signed, mut listed) = (None, None);
        let list = list();

        let staged = workspace
            .stage(
                Flavor::DevItem(ITEM),
                Signer {
                    manifest: Box::new(|manifest| {
                        signed = Some(std::fs::read(manifest).expect("the manifest to sign"));
                        Ok(SIGNATURE.to_owned())
                    }),
                    access: Some((
                        &list,
                        Box::new(|access| {
                            listed = Some(std::fs::read(access).expect("the list to sign"));
                            Ok(SIGNATURE.replace('5', "6"))
                        }),
                    )),
                    kept: &[],
                },
            )
            .expect("staged");

        let folder = workspace.staged("-dev");
        let version = modules::version();
        let asset = manifest::asset_name(version);
        let mut expected = vec![
            DESCRIPTION_FILE.to_owned(),
            manifest::FILE.to_owned(),
            verify::FILE.to_owned(),
            access::FILE.to_owned(),
            access::SIGNATURE_FILE.to_owned(),
            LICENCES.0.to_owned(),
            asset.clone(),
        ];
        expected.sort_unstable();
        assert_eq!(names(&folder), expected);
        let core = release::stand_in(&workspace.root(), CLOSED, "a core");
        assert_eq!(std::fs::read(folder.join(&asset)).expect("read"), core);
        let text = std::fs::read(folder.join(manifest::FILE)).expect("read");
        assert_eq!(
            Manifest::parse(&text).expect("parsed"),
            Manifest::of_core(version, abi::ABI, &core).expect("a manifest")
        );
        assert_eq!(signed.as_deref(), Some(text.as_slice()));
        let list_text = std::fs::read(folder.join(access::FILE)).expect("read");
        assert_eq!(list_text, list.to_text().as_bytes());
        assert_eq!(listed.as_deref(), Some(list_text.as_slice()));
        assert_eq!(
            std::fs::read_to_string(folder.join(access::SIGNATURE_FILE)).expect("read"),
            SIGNATURE.replace('5', "6")
        );
        assert_eq!(
            std::fs::read_to_string(folder.join(verify::FILE)).expect("read"),
            SIGNATURE
        );
        assert_eq!(
            std::fs::read_to_string(folder.join(DESCRIPTION_FILE)).expect("read"),
            "{\n\t\"allow_add_mods\": true,\n\t\"custom_icons\": false,\n\t\
             \"description\": \"Closed test builds of Retrofit, not for general use.\",\n\t\
             \"fileId\": 3800000001,\n\t\"localId\": \"09d9bd4d-e32c-4d44-86b0-df86b650435b\",\n\t\
             \"name\": \"Project Retrofit [DEV]\",\n\t\"type\": \"Blocks and Parts\",\n\t\"version\": 2\n}\n"
        );
        let summary = staged.summary();
        assert!(
            summary.contains("3800000001") && summary.contains("7 files"),
            "{summary}"
        );
        assert!(
            summary.contains(&format!("players already on {version} keep their core")),
            "{summary}"
        );
    }

    #[test]
    fn the_public_item_is_one_of_its_own_with_no_access_list() {
        let workspace = Workspace::new("public", PUBLIC, "a core");
        let staged = workspace.stage(Flavor::ReleaseItem(ITEM), signing(SIGNATURE));
        let summary = staged.expect("staged").summary();
        assert!(
            summary.contains("3800000001, Project Retrofit (5 files"),
            "{summary}"
        );
        let folder = workspace.staged("");
        let mut expected = [
            DESCRIPTION_FILE.to_owned(),
            manifest::FILE.to_owned(),
            verify::FILE.to_owned(),
            LICENCES.0.to_owned(),
            manifest::asset_name(modules::version()),
        ];
        expected.sort_unstable();
        assert_eq!(names(&folder), expected);
        let text = std::fs::read_to_string(folder.join(DESCRIPTION_FILE)).expect("read");
        assert!(
            text.contains("\"name\": \"Project Retrofit\",") && text.contains(RELEASE.local_id)
        );
        assert_ne!(RELEASE.local_id, DEV.local_id);
    }

    #[test]
    fn the_dev_item_alone_is_staged_with_an_access_list_and_only_with_its_own() {
        let workspace = Workspace::new("lists", CLOSED, "a core");
        let own = list();
        let others = Access::new(ITEM + 1, own.issued, own.members.clone()).expect("a list");
        let refused = |flavor: Flavor, list: Option<&Access>| {
            let signer = Signer {
                manifest: Box::new(|_| Ok(SIGNATURE.to_owned())),
                access: list.map(|list| {
                    let sign: SignFile<'_> = Box::new(|_| Ok(SIGNATURE.to_owned()));
                    (list, sign)
                }),
                kept: &[],
            };
            let staged = workspace.stage(flavor, signer);
            staged.expect_err("refused").to_string()
        };
        let alone = "the DEV item, and it alone, carries an access list";
        assert_eq!(refused(Flavor::DevItem(ITEM), None), alone);
        assert_eq!(refused(Flavor::ReleaseItem(ITEM), Some(&own)), alone);
        assert!(refused(Flavor::DevItem(ITEM), Some(&others)).contains("the access list is item"));
        assert!(refused(Flavor::Plain, None).contains("nothing to stage"));
        assert!(!workspace.root().join("dist").exists());
    }

    #[test]
    fn a_signature_that_is_not_ed25519_stops_the_staging() {
        let workspace = Workspace::new("unsigned", PUBLIC, "a core");
        let error = workspace.refused("error: no such binary");
        assert!(error.contains("not an Ed25519 signature"), "{error}");
    }

    #[test]
    fn a_core_naming_this_machine_or_asking_the_test_feed_is_refused() {
        let workspace = Workspace::new("leaking", PUBLIC, "");
        let built_as = |text: &str| {
            let core = release::stand_in(&workspace.root(), PUBLIC, text);
            std::fs::write(&workspace.built.core, core).expect("a core");
        };
        built_as(&format!("in {}", workspace.dir.join("umbrella").display()));
        let error = workspace.refused(SIGNATURE);
        assert!(error.contains("names a path of this machine"), "{error}");

        built_as("http://127.0.0.1:8765/");
        let error = workspace.refused(SIGNATURE);
        assert!(error.contains("local-feed test build"), "{error}");
    }

    #[test]
    fn a_staged_file_holding_a_private_key_is_refused() {
        let secret = [0x3c; verify::KEY_BYTES];
        let workspace = Workspace::new("secret", PUBLIC, &verify::to_hex(&secret));
        let kept = [OwnerKey::from_secret("the first", &mut { secret })];
        let signer = Signer {
            kept: &kept,
            ..signing(SIGNATURE)
        };
        let staged = workspace.stage(PUBLIC, signer);
        let error = staged.expect_err("refused").to_string();
        assert!(error.contains("private half"), "{error}");
        assert!(!workspace.staged("").exists());
    }

    #[test]
    fn a_core_of_another_build_is_never_signed() {
        let workspace = Workspace::new("other-build", Flavor::ReleaseItem(ITEM + 1), "a core");
        let error = workspace.refused(SIGNATURE);
        assert!(error.contains("is not the build asked for"), "{error}");
    }

    #[test]
    fn a_core_over_what_an_item_may_carry_is_refused() {
        let too_long = usize::try_from(layout::MOST_CORE_BYTES + 1).expect("fits");
        let workspace = Workspace::new("oversized", PUBLIC, &"0".repeat(too_long));
        let error = workspace.refused(SIGNATURE);
        assert!(error.contains("over the"), "{error}");
    }

    #[test]
    fn the_descriptions_texts_need_no_json_escape() {
        let texts = [&RELEASE, &DEV].map(|about| [about.name, about.description, about.local_id]);
        for text in texts.into_iter().flatten().chain([TYPE]) {
            assert!(
                !text.contains(['"', '\\']) && !text.chars().any(char::is_control),
                "{text}"
            );
        }
    }
}
