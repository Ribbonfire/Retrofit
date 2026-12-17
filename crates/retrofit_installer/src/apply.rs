//! Runs a plan's steps in `Release`, with the folders it works in pinned while they run ([`pinned`]).
//!
//! Every change can be undone. A file is written beside its target, flushed and renamed over it; the file it replaces
//! is kept in memory; a deleted file is renamed aside until the plan ends. A failed step therefore rolls back every
//! step before it, newest first. The game folder holds the game's runtime throughout, and a failed undo never loses its
//! last copy. The caller checks first that the game is not running, since a loaded DLL cannot be replaced. A run cut
//! short by a crash or power loss leaves the record marked `installing`, and installing again repairs it; the
//! temporary files it left are cleared when the next plan starts.

use std::ffi::OsString;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use crate::pinned::{self, Pinned};
use crate::plan::{Plan, Step};
use crate::record::{self, Name};
use crate::tree;

/// Suffixes of the files kept beside a target: `NEW` holds the next bytes until they are renamed over it (the updater
/// writes a core through the same suffix), `ASIDE` the file itself while its deletion can still be undone.
pub const NEW: &str = retrofit_update::layout::WRITING_SUFFIX;
pub const ASIDE: &str = ".retrofit-old";
// The most the setup reads of a file it replaces; the largest file it carries, the core, is a few megabytes.
const READ_LIMIT: u64 = 64 << 20;
// Created to test whether this account may write to a folder.
const PROBE: &str = "retrofit-setup.probe";

/// A step that failed, and how the rollback went.
#[derive(Debug)]
pub struct Failure {
    pub step: String,
    pub error: io::Error,
    /// What could not be restored; empty when the folder is as it was.
    pub not_rolled_back: Vec<String>,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Could not {}: {}", self.step, self.error)?;
        if self.not_rolled_back.is_empty() {
            write!(f, ". Everything done before it was put back.")
        } else {
            write!(f, ". Not put back: {}.", self.not_rolled_back.join("; "))
        }
    }
}

impl std::error::Error for Failure {}

/// How far a running plan has got, for the window. The count covers the changes the page listed ([`Plan::changes`]),
/// so it matches what the player agreed to; the record's own steps are not counted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    /// A change starts, with `done` of the plan's changes finished; `what` is how the page listed it.
    Change { done: usize, what: String },
    /// `step` failed, and the steps before it are being undone, newest first.
    RollingBack { step: String },
}

/// Runs `plan` in `release`, the folder holding ScrapMechanic.exe. `observe` is called before each change and when a
/// failure starts the rollback.
pub fn apply(
    release: &Path,
    plan: &Plan<'_>,
    mut observe: impl FnMut(Progress),
) -> Result<(), Failure> {
    let folders = folders(plan);
    let (release, mut pinned) = hold(release, &folders).map_err(|error| Failure {
        step: "hold the game's Release folder".to_owned(),
        error,
        not_rolled_back: Vec::new(),
    })?;
    clear_leftovers(&release, &folders);
    let mut done = 0;
    let mut journal = Vec::new();
    for step in &plan.steps {
        if step.is_change() {
            observe(Progress::Change {
                done,
                what: step.describe(),
            });
        }
        if let Err(error) = run(&release, step, &mut pinned, &mut journal) {
            observe(Progress::RollingBack {
                step: step.describe(),
            });
            return Err(Failure {
                step: step.describe(),
                error,
                not_rolled_back: roll_back(journal, &mut pinned),
            });
        }
        done += usize::from(step.is_change());
    }
    delete_set_aside(&mut journal);
    Ok(())
}

/// Whether this account is denied creating a file in `release` or its `DLLModules`. Running as administrator fixes
/// that, unlike a read-only file or one another program holds open.
pub fn only_administrators_may_write(release: &Path) -> bool {
    [
        release.to_path_buf(),
        release.join(&*Name::Modules.relative()),
    ]
    .iter()
    .filter(|folder| folder.is_dir())
    .any(|folder| {
        let probe = folder.join(PROBE);
        let _ = fs::remove_file(&probe);
        match OpenOptions::new().write(true).create_new(true).open(&probe) {
            Ok(file) => {
                drop(file);
                let _ = fs::remove_file(&probe);
                false
            }
            Err(error) => error.kind() == io::ErrorKind::PermissionDenied,
        }
    })
}

// Every folder below `Release` the plan works in, each listed after its parent: always DLLModules, plus the folders
// of the files it writes and deletes.
fn folders(plan: &Plan<'_>) -> Vec<PathBuf> {
    fn add(folders: &mut Vec<PathBuf>, folder: &Path) {
        for folder in folder
            .ancestors()
            .filter(|folder| !folder.as_os_str().is_empty())
        {
            if !folders.iter().any(|known| known == folder) {
                folders.push(folder.to_path_buf());
            }
        }
    }
    let mut folders = Vec::new();
    add(&mut folders, Path::new(&*Name::Modules.relative()));
    for step in &plan.steps {
        let file = match step {
            Step::RemoveFolder(folder) | Step::DeleteFiles { folder, .. } => {
                add(&mut folders, Path::new(folder));
                continue;
            }
            Step::MakeFolder(relative) | Step::Delete(relative) => PathBuf::from(relative),
            Step::Write(name, _) => PathBuf::from(&*name.relative()),
            Step::CarrySettings(_) => PathBuf::from(&*Name::Ini.relative()),
            Step::WriteSlots(_) => PathBuf::from(tree::SLOTS),
            Step::WriteRecord(_) | Step::DeleteRecord => PathBuf::from(record::FILE),
            Step::MoveOriginal | Step::RestoreOriginal => continue,
        };
        if let Some(folder) = file.parent() {
            add(&mut folders, folder);
        }
    }
    folders.sort_by_key(|folder| folder.components().count());
    folders
}

// `release` as the file system names it, held together with every folder above it and the plan's folders that exist.
fn hold(release: &Path, folders: &[PathBuf]) -> io::Result<(PathBuf, Pinned)> {
    let release = pinned::final_path(release)?;
    let mut pinned = Pinned::hold(&release)?;
    for folder in folders {
        let path = release.join(folder);
        match fs::symlink_metadata(&path) {
            // A junction, a link or a file in its place is refused here.
            Ok(_) => pinned.push(&path)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok((release, pinned))
}

// Clears the temporary files an interrupted run left beside the names this setup writes or deletes: in DLLModules,
// which other mods share, only beside those names; in Retrofit's own folders, beside any name. Nothing else is
// touched. A leftover that cannot be deleted stays, and a step that needs its name fails and rolls back.
fn clear_leftovers(release: &Path, folders: &[PathBuf]) {
    for name in [Name::Slot, Name::Original, Name::Dll].map(|name| name.relative().into_owned()) {
        for suffix in [NEW, ASIDE] {
            let _ = fs::remove_file(beside(&release.join(&*name), suffix));
        }
    }
    for folder in folders
        .iter()
        .filter(|folder| folder.starts_with(tree::FOLDER))
    {
        let Ok(entries) = fs::read_dir(release.join(folder)) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(NEW) || name.ends_with(ASIDE) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

// How to undo one change.
enum Undo {
    /// Put these bytes back at `path`, or delete it if it did not exist.
    Put {
        path: PathBuf,
        bytes: Option<Vec<u8>>,
    },
    /// A file renamed aside to be deleted when the plan ends; undone by renaming it back.
    SetAside {
        path: PathBuf,
        aside: PathBuf,
    },
    RemoveDir(PathBuf),
    /// The game's `runtime` was copied from `slot` to `original`, which held `before`. Undone by restoring
    /// `original`, but only while the slot holds the runtime.
    CopiedRuntime {
        slot: PathBuf,
        original: PathBuf,
        before: Option<Vec<u8>>,
        runtime: Vec<u8>,
    },
    /// The game's `runtime` was moved from `original` over the `injector` in `slot`. Undone by putting the runtime
    /// back aside first, then the injector.
    MovedRuntime {
        slot: PathBuf,
        original: PathBuf,
        injector: Vec<u8>,
        runtime: Vec<u8>,
    },
}

fn run(
    release: &Path,
    step: &Step<'_>,
    pinned: &mut Pinned,
    journal: &mut Vec<Undo>,
) -> io::Result<()> {
    let at = |name: Name| release.join(&*name.relative());
    match step {
        Step::MakeFolder(relative) => {
            let folder = release.join(relative);
            fs::create_dir(&folder)?;
            if let Err(error) = pinned.push(&folder) {
                let _ = fs::remove_dir(&folder);
                return Err(error);
            }
            journal.push(Undo::RemoveDir(folder));
        }
        Step::WriteRecord(record) => put(
            &release.join(record::FILE),
            record.to_text().as_bytes(),
            journal,
        )?,
        Step::Write(name, bytes) => put(&at(*name), bytes, journal)?,
        Step::CarrySettings(bytes) => put(&at(Name::Ini), bytes, journal)?,
        Step::WriteSlots(slots) => put(
            &release.join(tree::SLOTS),
            slots.to_text().as_bytes(),
            journal,
        )?,
        Step::Delete(relative) => set_aside(&release.join(relative), journal)?,
        Step::DeleteFiles { folder, files } => {
            for file in files {
                set_aside(&release.join(folder).join(file), journal)?;
            }
        }
        Step::DeleteRecord => set_aside(&release.join(record::FILE), journal)?,
        Step::MoveOriginal => {
            let (slot, original) = (at(Name::Slot), at(Name::Original));
            let runtime = read_there(&slot)?;
            let before = pinned::read_plain(&original, READ_LIMIT)?;
            replace(&original, &runtime)?;
            journal.push(Undo::CopiedRuntime {
                slot,
                original,
                before,
                runtime,
            });
        }
        Step::RestoreOriginal => {
            let (slot, original) = (at(Name::Slot), at(Name::Original));
            let (injector, runtime) = (read_there(&slot)?, read_there(&original)?);
            fs::rename(&original, &slot)?;
            journal.push(Undo::MovedRuntime {
                slot,
                original,
                injector,
                runtime,
            });
        }
        Step::RemoveFolder(relative) => {
            // These are the plan's last steps, so the files set aside are deleted now and the folder can be empty.
            delete_set_aside(journal);
            let folder = release.join(relative);
            pinned.let_go(&folder);
            // A folder that still holds anything (another mod's files, the player's own) simply stays. The steps after
            // this one only remove folders too, and none of them can fail, so there is nothing to undo.
            let _ = fs::remove_dir(&folder);
        }
    }
    Ok(())
}

fn put(path: &Path, bytes: &[u8], journal: &mut Vec<Undo>) -> io::Result<()> {
    let before = pinned::read_plain(path, READ_LIMIT)?;
    replace(path, bytes)?;
    journal.push(Undo::Put {
        path: path.to_path_buf(),
        bytes: before,
    });
    Ok(())
}

fn read_there(path: &Path) -> io::Result<Vec<u8>> {
    pinned::read_plain(path, READ_LIMIT)?.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} is missing", path.display()),
        )
    })
}

// Renames `path` aside, where it stays until the plan ends. Renaming moves a link itself, never what it points to.
fn set_aside(path: &Path, journal: &mut Vec<Undo>) -> io::Result<()> {
    let aside = beside(path, ASIDE);
    match fs::rename(path, &aside) {
        Ok(()) => {
            journal.push(Undo::SetAside {
                path: path.to_path_buf(),
                aside,
            });
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

// Deletes the files set aside so far; from here on their deletion is final.
fn delete_set_aside(journal: &mut Vec<Undo>) {
    journal.retain(|undo| match undo {
        Undo::SetAside { aside, .. } => {
            // One that cannot be deleted now is cleared when the next plan starts.
            let _ = fs::remove_file(aside);
            false
        }
        _ => true,
    });
}

// Writes `bytes` beside `path` as a new file, flushes them to disk, then renames the file over `path` in one step, so
// the target is never half written. Without the flush a power cut can keep the rename and lose the data. The new file
// is never created through a link: if its name is already taken, the step fails.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = beside(path, NEW);
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
        .and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

fn roll_back(journal: Vec<Undo>, pinned: &mut Pinned) -> Vec<String> {
    let mut failed = Vec::new();
    for undo in journal.into_iter().rev() {
        let (what, result) = match &undo {
            Undo::Put { path, bytes } => {
                (path.display().to_string(), put_back(path, bytes.as_deref()))
            }
            Undo::SetAside { path, aside } => (path.display().to_string(), fs::rename(aside, path)),
            Undo::RemoveDir(path) => {
                pinned.let_go(path);
                (path.display().to_string(), fs::remove_dir(path))
            }
            Undo::CopiedRuntime {
                slot,
                original,
                before,
                runtime,
            } => (
                original.display().to_string(),
                match pinned::read_plain(slot, READ_LIMIT) {
                    Ok(Some(there)) if there == *runtime => put_back(original, before.as_deref()),
                    _ => Err(io::Error::other(
                        "kept, as it is the game's runtime and the slot does not hold it",
                    )),
                },
            ),
            Undo::MovedRuntime {
                slot,
                original,
                injector,
                runtime,
            } => (
                slot.display().to_string(),
                replace(original, runtime).and_then(|()| replace(slot, injector)),
            ),
        };
        if let Err(error) = result {
            failed.push(format!("{what} ({error})"));
        }
    }
    failed
}

// Restores `bytes` at `path`, or removes the file when there was none.
fn put_back(path: &Path, bytes: Option<&[u8]>) -> io::Result<()> {
    match bytes {
        Some(bytes) => replace(path, bytes),
        None => match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        },
    }
}
