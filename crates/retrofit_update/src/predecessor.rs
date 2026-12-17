//! Replacing an install of VSRCore, Retrofit's name until 0.5.4.
//!
//! The injector loads every `*.dll` in `DLLModules`, so a VSRCore loader left next to Retrofit's would hook the same
//! places in the game twice. The setup and `cargo xtask deploy` remove a VSRCore install and carry its settings over,
//! and a core that still finds VSRCore's loader does not start.
//!
//! A VSRCore install is every file in `DLLModules` whose name starts with `vsrcore` (the loader, plus what versions
//! before 0.4.2 kept next to it: the settings, the log, the setup record, the crash marker and copies left by
//! interrupted writes) and the whole `DLLModules\VSRCore` folder.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// VSRCore's loader, in `DLLModules`.
pub const LOADER: &str = "vsrcore.dll";
/// VSRCore's folder, in `DLLModules`.
pub const FOLDER: &str = "VSRCore";
// Every VSRCore file directly in `DLLModules` starts with this, in any letter case.
const PREFIX: &str = "vsrcore";
// VSRCore's settings: in its folder from 0.4.2 on, next to the loader before that.
const SETTINGS: [&str; 2] = [r"VSRCore\vsrcore.ini", "vsrcore.ini"];
// Size limit for carried-over settings; VSRCore's own file is under 4 KiB.
const MOST_SETTINGS_BYTES: u64 = 64 << 10;

/// A VSRCore install in a `DLLModules` folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Install {
    /// Its files, relative to `DLLModules`.
    pub files: Vec<PathBuf>,
    /// Its folders, relative to `DLLModules`, deepest first so that each is empty by the time it is removed.
    pub folders: Vec<PathBuf>,
    /// The player's settings, if any.
    pub settings: Option<Vec<u8>>,
}

impl Install {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.folders.is_empty()
    }
}

/// Finds the VSRCore install in `modules_dir`, or returns an empty one. A link anywhere inside it is an error, so
/// nothing outside `DLLModules` is ever mistaken for part of VSRCore.
pub fn find(modules_dir: &Path) -> io::Result<Install> {
    let mut install = Install::default();
    let entries = match fs::read_dir(modules_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(install),
        Err(error) => return Err(error),
    };
    for entry in sorted(entries)? {
        let name = entry.file_name();
        let kind = entry.file_type()?;
        let lowered = name.to_string_lossy().to_lowercase();
        if lowered == FOLDER.to_lowercase() {
            refuse_link(&entry.path(), &kind)?;
            walk(modules_dir, Path::new(&name), &mut install)?;
        } else if kind.is_file() && lowered.starts_with(PREFIX) {
            install.files.push(PathBuf::from(&name));
        }
    }
    install.settings = settings(modules_dir)?;
    Ok(install)
}

fn sorted(entries: fs::ReadDir) -> io::Result<Vec<fs::DirEntry>> {
    let mut entries = entries.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    Ok(entries)
}

// Adds everything under `relative`, then the folder itself, so a folder always comes after its contents.
fn walk(modules_dir: &Path, relative: &Path, install: &mut Install) -> io::Result<()> {
    for entry in sorted(fs::read_dir(modules_dir.join(relative))?)? {
        let kind = entry.file_type()?;
        refuse_link(&entry.path(), &kind)?;
        let child = relative.join(entry.file_name());
        if kind.is_dir() {
            walk(modules_dir, &child, install)?;
        } else {
            install.files.push(child);
        }
    }
    install.folders.push(relative.to_path_buf());
    Ok(())
}

fn refuse_link(path: &Path, kind: &fs::FileType) -> io::Result<()> {
    // Junctions report as symlinks too.
    if kind.is_symlink() {
        return Err(io::Error::other(format!(
            "{} is a link, so it is not taken for VSRCore's",
            path.display()
        )));
    }
    Ok(())
}

// The settings VSRCore would have used: the first entry of `SETTINGS` that is a plain file. Links are skipped, so
// nothing outside is read.
fn settings(modules_dir: &Path) -> io::Result<Option<Vec<u8>>> {
    for relative in SETTINGS {
        let path = modules_dir.join(relative);
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() => metadata,
            Ok(_) => continue,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if metadata.len() > MOST_SETTINGS_BYTES {
            return Err(io::Error::other(format!(
                "{} is {} bytes, more than VSRCore's settings ever were",
                path.display(),
                metadata.len()
            )));
        }
        return fs::read(&path).map(Some);
    }
    Ok(None)
}

/// Deletes `install` from `modules_dir` and returns a message for each file or folder that could not be removed.
pub fn remove(modules_dir: &Path, install: &Install) -> Vec<String> {
    let mut left = Vec::new();
    for file in &install.files {
        if let Err(error) = fs::remove_file(modules_dir.join(file)) {
            left.push(format!(
                r"DLLModules\{} could not be deleted: {error}",
                file.display()
            ));
        }
    }
    for folder in &install.folders {
        if let Err(error) = fs::remove_dir(modules_dir.join(folder)) {
            left.push(format!(
                r"DLLModules\{} could not be removed: {error}",
                folder.display()
            ));
        }
    }
    left
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    struct Modules(TestFolder);

    impl Modules {
        fn new(name: &str) -> Self {
            let dir = TestFolder::new(name);
            Self(dir)
        }

        fn put(&self, relative: &str, text: &str) {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().expect("a folder")).expect("its folder");
            fs::write(path, text).expect("a file");
        }
    }

    fn paths(list: &[PathBuf]) -> Vec<String> {
        list.iter().map(|path| path.display().to_string()).collect()
    }

    #[test]
    fn a_vsrcore_install_is_its_files_beside_the_loader_and_its_folder_whole() {
        let modules = Modules::new("whole");
        modules.put("vsrcore.dll", "loader");
        modules.put("VSRCore.dll.vsr-old", "a cut write's");
        modules.put("vsrcore.log", "an old log");
        modules.put(r"VSRCore\vsrcore.ini", "physics_level=keep\n");
        modules.put(r"VSRCore\0.5.3\vsrcore_core.dll", "core");
        modules.put(r"VSRCore\dev_corner\icons\hat.png", "icon");
        modules.put("retrofit.dll", "Retrofit's");
        modules.put("other.dll", "another mod");
        modules.put(r"Retrofit\retrofit.ini", "Retrofit's settings");
        let install = find(&modules.0).expect("found");
        assert_eq!(
            paths(&install.files),
            [
                r"VSRCore\0.5.3\vsrcore_core.dll",
                r"VSRCore\dev_corner\icons\hat.png",
                r"VSRCore\vsrcore.ini",
                "VSRCore.dll.vsr-old",
                "vsrcore.dll",
                "vsrcore.log",
            ]
        );
        assert_eq!(
            paths(&install.folders),
            [
                r"VSRCore\0.5.3",
                r"VSRCore\dev_corner\icons",
                r"VSRCore\dev_corner",
                "VSRCore",
            ]
        );
        assert_eq!(
            install.settings.as_deref(),
            Some(&b"physics_level=keep\n"[..])
        );
        assert_eq!(remove(&modules.0, &install), Vec::<String>::new());
        assert!(find(&modules.0).expect("found again").is_empty());
        for kept in ["retrofit.dll", "other.dll", r"Retrofit\retrofit.ini"] {
            assert!(modules.0.join(kept).is_file(), "{kept}");
        }
    }

    #[test]
    fn the_settings_beside_an_old_loader_count_only_without_the_folders() {
        let modules = Modules::new("settings");
        modules.put("vsrcore.ini", "beside");
        assert_eq!(
            find(&modules.0).expect("found").settings.as_deref(),
            Some(&b"beside"[..])
        );
        modules.put(r"VSRCore\vsrcore.ini", "in the folder");
        assert_eq!(
            find(&modules.0).expect("found").settings.as_deref(),
            Some(&b"in the folder"[..])
        );
        modules.put(
            r"VSRCore\vsrcore.ini",
            &"#".repeat(MOST_SETTINGS_BYTES as usize + 1),
        );
        assert!(
            find(&modules.0).is_err(),
            "a settings file too long to be VSRCore's"
        );
    }

    #[test]
    fn no_vsrcore_is_an_empty_install() {
        let modules = Modules::new("none");
        modules.put("retrofit.dll", "Retrofit's");
        let install = find(&modules.0).expect("found");
        assert!(install.is_empty() && install.settings.is_none());
        assert!(
            find(&modules.0.join("missing"))
                .expect("no folder")
                .is_empty()
        );
    }

    #[test]
    fn a_link_in_vsrcores_folder_is_refused() {
        let modules = Modules::new("link");
        modules.put(r"VSRCore\vsrcore.ini", "settings");
        let outside = modules.0.join("outside");
        fs::create_dir_all(&outside).expect("a folder outside");
        let link = modules.0.join(r"VSRCore\elsewhere");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .output()
            .expect("cmd runs");
        assert!(made.status.success(), "a junction: {made:?}");
        let error = find(&modules.0).expect_err("a junction is no part of VSRCore");
        assert!(error.to_string().contains("is a link"), "{error}");
    }
}
