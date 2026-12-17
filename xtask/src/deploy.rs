//! `cargo xtask deploy`: copies a release build straight into the game's `DLLModules`.
//!
//! The loader goes into `DLLModules`, the core into its version folder, and `slots.txt` is written to point at it. The
//! default settings are added to `DLLModules\Retrofit` only when there are none; an existing `retrofit.ini` is never
//! replaced. Files in `DLLModules` that disable Retrofit or one of its parts, or that Retrofit replaces, are reported
//! as notes. A VSRCore install is removed first, as the setup does, and its settings are carried over when Retrofit
//! has none (`retrofit_update::predecessor`).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use retrofit_installer::noted;
use retrofit_update::{layout, predecessor};

use crate::modules;
use crate::release::Built;

/// Where the deployed retrofit.ini came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Settings {
    /// The existing file, left untouched.
    Kept,
    /// The package's defaults, since there was none.
    Default,
    /// VSRCore's, carried over.
    Vsrcore,
}

#[derive(Debug)]
pub struct Deployed {
    modules: PathBuf,
    settings: Settings,
    notes: Vec<String>,
}

impl Deployed {
    pub fn summary(&self) -> String {
        let ini = match self.settings {
            Settings::Kept => "its retrofit.ini kept",
            Settings::Default => "the default retrofit.ini added",
            Settings::Vsrcore => "VSRCore's settings written as retrofit.ini",
        };
        let mut text = format!(
            "deployed Retrofit {} into {} ({ini})",
            modules::version(),
            self.modules.display()
        );
        for note in &self.notes {
            text.push_str("\nnote: ");
            text.push_str(note);
        }
        text
    }
}

/// Writes `built` into `modules`, plus `ini` if no settings file exists yet. Refuses while the game runs: a loaded DLL
/// cannot be replaced, and the settings are only read at startup.
pub fn deploy(built: &Built, ini: &Path, modules: &Path, game_running: bool) -> Result<Deployed> {
    if game_running {
        bail!(
            "Scrap Mechanic is running: close it, then deploy into {} again",
            modules.display()
        );
    }
    if !modules.is_dir() {
        bail!(
            "{} does not exist: install SM-DLL-Injector first and create this folder, as its README says",
            modules.display()
        );
    }
    let vsrcore = predecessor::find(modules).context("VSRCore's install in DLLModules")?;
    modules::write(built, modules)?;
    let installed_ini = layout::folder(modules).join(layout::INI_FILE);
    let settings = match (&vsrcore.settings, installed_ini.exists()) {
        (_, true) => Settings::Kept,
        (Some(settings), false) => {
            std::fs::write(&installed_ini, settings)
                .with_context(|| format!("{} not written", installed_ini.display()))?;
            Settings::Vsrcore
        }
        (None, false) => {
            std::fs::copy(ini, &installed_ini)
                .with_context(|| format!("{} could not be copied", ini.display()))?;
            Settings::Default
        }
    };
    let mut notes = Vec::new();
    if !vsrcore.is_empty() {
        let said = match (&vsrcore.settings, settings) {
            (None, _) => "it had no settings",
            (Some(_), Settings::Vsrcore) => "its settings are Retrofit's now",
            (Some(_), Settings::Kept | Settings::Default) => "Retrofit's own settings stay",
        };
        notes.push(format!(
            "VSRCore, Retrofit's former name, removed ({} files); {said}",
            vsrcore.files.len()
        ));
        notes.extend(predecessor::remove(modules, &vsrcore));
    }
    notes.extend(noted::notes(modules));
    Ok(Deployed {
        modules: modules.to_path_buf(),
        settings,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;
    use retrofit_update::slots::Slots;

    use super::*;

    const INI: &str = r"Retrofit\retrofit.ini";

    struct Folders {
        _root: TestFolder,
        built: Built,
        ini: PathBuf,
        modules: PathBuf,
    }

    impl Folders {
        fn new(name: &str) -> Self {
            let root = TestFolder::new(name);
            let modules = root.join("DLLModules");
            std::fs::create_dir_all(&modules).expect("a temp DLLModules");
            let built = Built {
                loader: root.join("loader.dll"),
                core: root.join("core.dll"),
            };
            let ini = root.join("default.ini");
            std::fs::write(&built.loader, b"new loader").expect("a stand-in loader");
            std::fs::write(&built.core, b"new core").expect("a stand-in core");
            std::fs::write(&ini, b"enabled=1").expect("a stand-in ini");
            Self {
                _root: root,
                built,
                ini,
                modules,
            }
        }

        fn deploy(&self, running: bool) -> Result<Deployed> {
            deploy(&self.built, &self.ini, &self.modules, running)
        }

        fn read(&self, name: &str) -> Vec<u8> {
            std::fs::read(self.modules.join(name)).expect("an installed file")
        }
    }

    #[test]
    fn a_fresh_folder_gets_the_release_and_the_default_settings() {
        let folders = Folders::new("fresh");
        let deployed = folders.deploy(false).expect("deployed");
        assert_eq!(deployed.settings, Settings::Default);
        assert!(deployed.notes.is_empty());
        assert_eq!(folders.read(modules::LOADER), b"new loader");
        assert_eq!(folders.read(&modules::written()[2]), b"new core");
        assert_eq!(folders.read(INI), b"enabled=1");
        let slots = Slots::load(&layout::folder(&folders.modules)).expect("slots.txt");
        assert_eq!(slots.current.version, modules::version());
    }

    #[test]
    fn the_release_is_replaced_and_the_players_settings_kept() {
        let folders = Folders::new("again");
        std::fs::write(folders.modules.join(modules::LOADER), b"old dll").expect("an old DLL");
        std::fs::create_dir_all(layout::folder(&folders.modules)).expect("Retrofit's folder");
        std::fs::write(folders.modules.join(INI), b"mode=safe").expect("the settings");
        let deployed = folders.deploy(false).expect("deployed");
        assert_eq!(deployed.settings, Settings::Kept);
        assert_eq!(folders.read(modules::LOADER), b"new loader");
        assert_eq!(folders.read(INI), b"mode=safe");
        assert!(deployed.summary().contains("its retrofit.ini kept"));
    }

    #[test]
    fn a_vsrcore_install_goes_and_its_settings_become_retrofits() {
        let folders = Folders::new("vsrcore");
        let vsrcore = folders.modules.join(predecessor::FOLDER);
        std::fs::create_dir_all(vsrcore.join("0.5.3")).expect("VSRCore's folders");
        std::fs::write(folders.modules.join(predecessor::LOADER), b"VSRCore").expect("its loader");
        std::fs::write(vsrcore.join("vsrcore.ini"), b"mode=safe").expect("the settings");
        std::fs::write(vsrcore.join(r"0.5.3\vsrcore_core.dll"), b"core").expect("its core");
        let deployed = folders.deploy(false).expect("deployed");
        assert_eq!(deployed.settings, Settings::Vsrcore);
        assert!(
            deployed
                .summary()
                .contains("(VSRCore's settings written as retrofit.ini)")
        );
        assert_eq!(folders.read(INI), b"mode=safe");
        assert!(!folders.modules.join(predecessor::LOADER).exists());
        assert!(!vsrcore.exists());
        assert_eq!(
            deployed.notes,
            ["VSRCore, Retrofit's former name, removed (3 files); its settings are Retrofit's now"]
        );
    }

    #[test]
    fn retrofits_own_settings_outrank_vsrcores() {
        let folders = Folders::new("both");
        std::fs::create_dir_all(layout::folder(&folders.modules)).expect("Retrofit's folder");
        std::fs::write(folders.modules.join(INI), b"mode=full").expect("Retrofit's settings");
        std::fs::write(folders.modules.join("vsrcore.ini"), b"mode=safe")
            .expect("VSRCore's, beside its loader");
        let deployed = folders.deploy(false).expect("deployed");
        assert_eq!(folders.read(INI), b"mode=full");
        assert!(!folders.modules.join("vsrcore.ini").exists());
        assert!(
            deployed.notes[0].ends_with("Retrofit's own settings stay"),
            "{:?}",
            deployed.notes
        );
    }

    #[test]
    fn a_running_game_or_a_missing_folder_is_refused_before_anything_is_written() {
        let folders = Folders::new("refused");
        let running = folders.deploy(true).expect_err("refused");
        assert!(running.to_string().contains("is running"), "{running}");
        assert!(!folders.modules.join(modules::LOADER).exists());
        std::fs::remove_dir(&folders.modules).expect("DLLModules removed");
        let missing = folders.deploy(false).expect_err("refused");
        assert!(missing.to_string().contains("SM-DLL-Injector"), "{missing}");
    }

    #[test]
    fn each_noted_file_in_dllmodules_gets_a_note() {
        let folders = Folders::new("notes");
        for (file, _) in noted::NOTED_FILES {
            std::fs::write(folders.modules.join(file), b"").expect("a noted file");
        }
        let deployed = folders.deploy(false).expect("deployed");
        assert_eq!(deployed.notes.len(), noted::NOTED_FILES.len());
        let summary = deployed.summary();
        assert!(
            summary.contains("note: vsr_hold.dll is there") && summary.contains("FastPhysics"),
            "{summary}"
        );
    }
}
