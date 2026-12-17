//! The release layout inside `DLLModules`: the loader, the core in its version folder, and a `slots.txt` that points
//! at that core. The package, `deploy` and the setup's payload all write it the same way.

use std::path::Path;

use anyhow::{Context, Result};
use retrofit_update::slots::{Slot, Slots};
use retrofit_update::version::Version;
use retrofit_update::{layout, sha256};

use crate::release::Built;

/// The loader's file name in `DLLModules`.
pub const LOADER: &str = "retrofit.dll";

/// The version this workspace builds.
pub fn version() -> Version {
    env!("CARGO_PKG_VERSION")
        .parse()
        .expect("the workspace version is checked by retrofit_update's tests")
}

/// Writes `built` into `modules`: the loader, `Retrofit\<version>\retrofit_core.dll`, and a `slots.txt` that makes that
/// core the current one with no previous version.
pub fn write(built: &Built, modules: &Path) -> Result<()> {
    std::fs::copy(&built.loader, modules.join(LOADER))
        .with_context(|| format!("{} not copied", built.loader.display()))?;
    let version = version();
    let core = layout::core_path(modules, version);
    let folder = core.parent().context("a core lies in a version folder")?;
    std::fs::create_dir_all(folder).with_context(|| format!("{} not made", folder.display()))?;
    let bytes = std::fs::read(&built.core)
        .with_context(|| format!("{} unreadable", built.core.display()))?;
    std::fs::write(&core, &bytes).with_context(|| format!("{} not written", core.display()))?;
    // A crash marker left by an earlier build of the same version would keep the new core from loading.
    let marker = folder.join(layout::CRASH_MARKER_FILE);
    if marker.exists() {
        std::fs::remove_file(&marker)
            .with_context(|| format!("{} not removed", marker.display()))?;
    }
    let slot = Slot {
        version,
        sha256: sha256::hex_digest(&bytes)?,
    };
    let versions = layout::folder(modules);
    Slots::installed(slot)
        .save(&versions)
        .with_context(|| format!("slots.txt not written in {}", versions.display()))
}

/// The files `write` creates, relative to `DLLModules`, with `/` as separator.
pub fn written() -> [String; 3] {
    let version = version();
    [
        LOADER.to_owned(),
        format!("{}/slots.txt", layout::FOLDER),
        format!("{}/{version}/{}", layout::FOLDER, layout::CORE_FILE),
    ]
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    #[test]
    fn the_loader_the_core_and_slots_naming_it_are_written_and_an_old_crash_marker_goes() {
        let root = TestFolder::new("modules");
        let modules = root.join("DLLModules");
        std::fs::create_dir_all(&modules).expect("a temp DLLModules");
        let built = Built {
            loader: root.join("loader.dll"),
            core: root.join("core.dll"),
        };
        std::fs::write(&built.loader, b"loader").expect("a stand-in loader");
        std::fs::write(&built.core, b"core").expect("a stand-in core");
        let core = layout::core_path(&modules, version());
        let marker = core.with_file_name(layout::CRASH_MARKER_FILE);
        std::fs::create_dir_all(marker.parent().expect("a version folder")).expect("made");
        std::fs::write(&marker, b"fault").expect("a marker of an earlier build");
        write(&built, &modules).expect("written");
        let marked = marker.exists();
        let read = |inside: &str| std::fs::read(modules.join(inside)).expect("a written file");
        let all_listed = written()
            .iter()
            .all(|inside| modules.join(inside).is_file());
        let slots = Slots::load(&layout::folder(&modules));
        let (loader, core) = (read(LOADER), read(&written()[2]));
        assert_eq!(loader, b"loader");
        assert_eq!(core, b"core");
        assert!(all_listed && !marked);
        let slots = slots.expect("slots.txt");
        assert_eq!(slots.current.version, version());
        assert_eq!(
            slots.current.sha256,
            sha256::hex_digest(b"core").expect("hashed")
        );
        assert_eq!((slots.fresh, slots.previous), (false, None));
    }
}
