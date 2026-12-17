//! Installs a verified core: writes it into its version folder, stages it in slots.txt and removes the folder of the
//! version it replaces.

use std::path::Path;
use std::{fs, io};

use retrofit_update::core_file::CoreFile;
use retrofit_update::manifest::Manifest;
use retrofit_update::slots::{self, Slot, Slots};
use retrofit_update::version::Version;
use retrofit_update::{disk, layout, trial};

use super::writing_slots;

/// Writes the new core into its version folder, then stages it in slots.txt, provided slots.txt still names
/// `running`; `checked` is the time of the feed check, if any. Returns the version slots.txt named before the running
/// one, once slots.txt no longer names it. An interruption before slots.txt is written leaves an unnamed folder, which
/// the next check overwrites.
///
/// A running version still on trial is not one to roll back to: the version before it is kept, and the running
/// version's folder (held open by its loaded core) gets a marker so the setup recognizes and removes it.
pub fn install(
    folder: &Path,
    running: Version,
    manifest: &Manifest,
    core: &[u8],
    checked: Option<u64>,
) -> io::Result<Option<Slot>> {
    let dir = folder.join(manifest.version.to_string());
    fs::create_dir_all(&dir)?;
    // A version that never ran here cannot have counted starts or left a marker or notice. Any such file is a leftover
    // that would make the loader roll back, keep the version disabled or suppress its notices.
    remove(&dir, &layout::RUN_FILES)?;
    let core_file = dir.join(layout::CORE_FILE);
    let mut temporary = core_file.as_os_str().to_owned();
    temporary.push(layout::WRITING_SUFFIX);
    disk::replace(&core_file, Path::new(&temporary), core)?;
    let _writing = writing_slots();
    let slots = Slots::load(folder)?;
    if slots.current.version != running {
        return Err(io::Error::other(format!(
            "{} now names {}, not the running {running}",
            slots::FILE,
            slots.current.version
        )));
    }
    let new = Slot {
        version: manifest.version,
        sha256: manifest.sha256.clone(),
    };
    let running_dir = folder.join(running.to_string());
    let has_run = slots.previous.is_none() || trial::unfinished(&running_dir).is_none();
    let mut staged = slots
        .stage(new, has_run)
        .ok_or_else(|| io::Error::other("slots.txt now names a version as high"))?;
    staged.checked = checked.or(staged.checked);
    staged.save(folder)?;
    if has_run {
        return Ok(slots.previous);
    }
    let why = format!(
        "{} came before the game got to its main menu with this version",
        manifest.version
    );
    // If the marker cannot be written, the folder stays and the setup asks about it.
    let _ = fs::write(running_dir.join(layout::CRASH_MARKER_FILE), why);
    Ok(None)
}

/// Deletes the folder of `old`, a version slots.txt no longer names (like Squirrel, only two versions are kept): its
/// core if it is still the one slots.txt named, the files it left by running, then the folder if it is empty. Returns
/// the text to append to the log line.
pub fn retire(folder: &Path, old: &Slot) -> String {
    let dir = folder.join(old.version.to_string());
    if !dir.is_dir() {
        return String::new();
    }
    let core = dir.join(layout::CORE_FILE);
    if core.exists() && CoreFile::check(&core, &old.sha256) != CoreFile::Intact {
        return format!(
            "; {}'s folder kept, its core is not the one slots.txt named",
            old.version
        );
    }
    let deleted = remove(&dir, &[layout::CORE_FILE])
        .and_then(|()| remove(&dir, &layout::RUN_FILES))
        .and_then(|()| fs::remove_dir(&dir));
    match deleted {
        Ok(()) => format!("; {} removed", old.version),
        Err(error) => format!("; {}'s folder kept ({error})", old.version),
    }
}

// Removes each of `names` from `dir`; a missing file is fine.
fn remove(dir: &Path, names: &[&str]) -> io::Result<()> {
    (names.iter()).try_for_each(|name| match fs::remove_file(dir.join(name)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    })
}
