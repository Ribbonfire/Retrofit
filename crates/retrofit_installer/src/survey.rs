//! Reads what the game's `Release` folder holds before anything is written: the loader slot and the runtime moved
//! aside, Retrofit's files and its folder of versions, the setup's record, and the other native mods in `DLLModules`.

use std::io;
use std::os::windows::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use retrofit_update::layout;
use retrofit_update::slots::{self, Slots};
use retrofit_update::test_build;
use retrofit_update::version::Version;
use retrofit_update::{predecessor, sha256};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

use crate::apply;
use crate::noted;
use crate::pinned;
use crate::record::{self, Name, Record};
use crate::tree;
use crate::version_info::{self, Identity};

// Read limits for the setup's record and for the DLLs the survey hashes.
const RECORD_LIMIT: u64 = 64 << 10;
const FILE_LIMIT: u64 = 64 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordState {
    None,
    Read(Record),
    /// A record that does not parse, with the reason.
    Damaged(String),
}

/// A file that is there: who made it, and the SHA-256 of its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub identity: Identity,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Survey {
    pub slot: Option<Found>,
    pub original: Option<Found>,
    pub modules: bool,
    /// The record in Retrofit's folder.
    pub record: RecordState,
    /// retrofit.dll's SHA-256.
    pub dll: Option<String>,
    /// Whether the settings are in Retrofit's folder.
    pub ini: bool,
    /// SHA-256 of a test build's notice ([`tree::TEST_NOTICE`]).
    pub test_notice: Option<String>,
    /// SHA-256 of the licence text ([`tree::LICENCES`]).
    pub licences: Option<String>,
    /// The files from [`tree::FOLDER_MADE`] that exist.
    pub folder_made: Vec<&'static str>,
    /// VSRCore, Retrofit's name before 0.5.4, if installed.
    pub vsrcore: Vsrcore,
    /// `DLLModules\Retrofit`, if it exists.
    pub versions: Option<Versions>,
    /// Every other `*.dll` in `DLLModules`, by name.
    pub other_dlls: Vec<String>,
    /// "<file> is there: <what it means>" for each noted file.
    pub notes: Vec<String>,
}

/// A VSRCore install ([`predecessor`]): what an install deletes, as paths in `Release`, and the settings it carries
/// over when Retrofit has none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vsrcore {
    pub files: Vec<String>,
    /// Deepest first.
    pub folders: Vec<String>,
    pub settings: Option<Settings>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub bytes: Vec<u8>,
    pub sha256: String,
}

impl Vsrcore {
    fn find(modules_dir: &Path) -> Result<Self> {
        let install = predecessor::find(modules_dir).context("VSRCore's install in DLLModules")?;
        let in_release =
            |path: &PathBuf| format!(r"{}\{}", Name::Modules.relative(), path.display());
        let settings = match install.settings {
            Some(bytes) => Some(Settings {
                sha256: sha256::hex_digest(&bytes)?,
                bytes,
            }),
            None => None,
        };
        Ok(Self {
            files: install.files.iter().map(in_release).collect(),
            folders: install.folders.iter().map(in_release).collect(),
            settings,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.folders.is_empty()
    }
}

/// What `DLLModules\Retrofit` holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Versions {
    pub slots: SlotsState,
    /// slots.txt.new, left by an interrupted write of slots.txt.
    pub slots_temp: bool,
    /// Every folder named as a version, oldest first.
    pub folders: Vec<VersionFolder>,
    /// The game's cache folder ([`tree::GAME_CACHE`]) if it exists, with the names of the tile world's cache files in
    /// its Data folder.
    pub game_cache: Option<Vec<String>>,
    /// The pictures folder ([`layout::PICTURES_FOLDER`]) if it exists, with the names of the pictures in it.
    pub pictures: Option<Vec<String>>,
    /// The skin rends folder ([`layout::SKIN_RENDS_FOLDER`]) if it exists, with the names of the rends and icons in it.
    pub skin_rends: Option<Vec<String>>,
    /// Everything else in it, by name; inside the cache, pictures and rends folders, by path from Retrofit's folder.
    pub others: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SlotsState {
    #[default]
    None,
    Read(Slots),
    /// A slots.txt that does not parse, with the reason.
    Damaged(String),
}

/// A version's folder: its core and what the core left there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionFolder {
    pub version: Version,
    /// The core's SHA-256.
    pub core: Option<String>,
    /// The files from [`layout::RUN_FILES`] that exist.
    pub made: Vec<&'static str>,
    /// Everything else in it, by name.
    pub others: Vec<String>,
}

impl Survey {
    /// The survey of `release`, the folder holding ScrapMechanic.exe.
    pub fn of(release: &Path) -> Result<Self> {
        Self::with(release, version_info::identify)
    }

    /// [`Survey::of`] with `identify` telling who made a DLL (tests pass their own).
    pub fn with(release: &Path, identify: impl Fn(&Path) -> Identity) -> Result<Self> {
        let modules_dir = release.join(&*Name::Modules.relative());
        for folder in [release, &modules_dir] {
            refuse_link(folder)?;
        }
        let found = |name: Name| -> Result<Option<Found>> {
            let path = release.join(&*name.relative());
            let Some(bytes) = read_if_there(&path, FILE_LIMIT)? else {
                return Ok(None);
            };
            Ok(Some(Found {
                identity: identify(&path),
                sha256: sha256::hex_digest(&bytes)?,
            }))
        };
        let record = record_state(&release.join(record::FILE))?;
        Ok(Self {
            slot: found(Name::Slot)?,
            original: found(Name::Original)?,
            modules: modules_dir.is_dir(),
            record,
            dll: digest_if_there(&release.join(&*Name::Dll.relative()))?,
            ini: release.join(&*Name::Ini.relative()).is_file(),
            test_notice: digest_if_there(&release.join(tree::TEST_NOTICE))?,
            licences: digest_if_there(&release.join(tree::LICENCES))?,
            folder_made: tree::FOLDER_MADE
                .into_iter()
                .filter(|file| release.join(tree::in_folder(file)).is_file())
                .collect(),
            vsrcore: Vsrcore::find(&modules_dir)?,
            versions: versions(&release.join(tree::FOLDER))?,
            other_dlls: other_dlls(&modules_dir)?,
            notes: noted::notes(&modules_dir),
        })
    }

    /// The record, if there is a readable one.
    pub fn recorded(&self) -> Option<&Record> {
        match &self.record {
            RecordState::Read(record) => Some(record),
            RecordState::None | RecordState::Damaged(_) => None,
        }
    }

    /// slots.txt, if there is a readable one.
    pub fn slots(&self) -> Option<&Slots> {
        match self.versions.as_ref().map(|versions| &versions.slots) {
            Some(SlotsState::Read(slots)) => Some(slots),
            _ => None,
        }
    }

    pub fn version_folder(&self, version: Version) -> Option<&VersionFolder> {
        self.versions
            .as_ref()?
            .folders
            .iter()
            .find(|folder| folder.version == version)
    }

    /// The version that runs here: slots.txt's, or the record's when slots.txt does not read.
    pub fn installed_version(&self) -> Option<Version> {
        self.slots()
            .map(|slots| slots.current.version)
            .or_else(|| self.recorded().map(|record| record.version))
    }
}

fn record_state(path: &Path) -> Result<RecordState> {
    Ok(match pinned::read_plain(path, RECORD_LIMIT) {
        Ok(None) => RecordState::None,
        Ok(Some(bytes)) => match std::str::from_utf8(&bytes) {
            Ok(text) => Record::parse(text).map_or_else(RecordState::Damaged, RecordState::Read),
            Err(_) => RecordState::Damaged("not UTF-8 text".to_owned()),
        },
        Err(error) if error.kind() == io::ErrorKind::FileTooLarge => {
            RecordState::Damaged("far longer than a record".to_owned())
        }
        Err(error) => {
            return Err(error).with_context(|| format!("{} could not be read", path.display()));
        }
    })
}

fn read_if_there(path: &Path, limit: u64) -> Result<Option<Vec<u8>>> {
    pinned::read_plain(path, limit).with_context(|| format!("{} could not be read", path.display()))
}

fn digest_if_there(path: &Path) -> Result<Option<String>> {
    let digest = read_if_there(path, FILE_LIMIT)?
        .map(|bytes| sha256::hex_digest(&bytes))
        .transpose()?;
    Ok(digest)
}

// A junction or symbolic link in place of a folder the setup changes would send every change somewhere else.
fn refuse_link(folder: &Path) -> Result<()> {
    match std::fs::symlink_metadata(folder) {
        Ok(metadata) if is_link(&metadata) => bail!(
            "{} is a link (a junction or a symbolic link), and this setup changes only plain folders",
            folder.display()
        ),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("{} could not be read", folder.display())),
    }
}

fn is_link(metadata: &std::fs::Metadata) -> bool {
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

// The names in `folder`, or `None` if it does not exist.
fn listed(folder: &Path) -> Result<Option<Vec<String>>> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error).with_context(|| format!("{} could not be listed", folder.display()));
        }
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.with_context(|| format!("{} could not be listed", folder.display()))?;
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    names.sort_unstable_by_key(|name| name.to_lowercase());
    Ok(Some(names))
}

// A temporary file an interrupted run of this setup left beside a name; the next run clears these.
fn setup_leftover(name: &str) -> bool {
    name.ends_with(apply::NEW) || name.ends_with(apply::ASIDE)
}

fn versions(folder: &Path) -> Result<Option<Versions>> {
    refuse_link(folder)?;
    let Some(names) = listed(folder)? else {
        return Ok(None);
    };
    let mut versions = Versions {
        slots: slots_state(&folder.join(slots::FILE))?,
        ..Versions::default()
    };
    for name in names {
        let path = folder.join(&name);
        if let Ok(version) = name.parse::<Version>() {
            refuse_link(&path)?;
            if path.is_dir() {
                versions.folders.push(version_folder(&path, version)?);
                continue;
            }
        }
        if name.eq_ignore_ascii_case(tree::GAME_CACHE) {
            refuse_link(&path)?;
            if path.is_dir() {
                versions.game_cache = Some(game_cache(&path, &mut versions.others)?);
                continue;
            }
        }
        if name.eq_ignore_ascii_case(layout::PICTURES_FOLDER) {
            refuse_link(&path)?;
            if path.is_dir() {
                let files = written(&path, layout::is_picture_file, &mut versions.others)?;
                versions.pictures = Some(files);
                continue;
            }
        }
        if name.eq_ignore_ascii_case(layout::SKIN_RENDS_FOLDER) {
            refuse_link(&path)?;
            if path.is_dir() {
                let is_ours = |file: &str| layout::skin_file_item(file).is_some();
                versions.skin_rends = Some(written(&path, is_ours, &mut versions.others)?);
                continue;
            }
        }
        let surveyed = [
            slots::FILE,
            layout::INI_FILE,
            record::FILE_NAME,
            test_build::FILE,
            tree::LICENCES_FILE,
        ]
        .into_iter()
        .chain(tree::FOLDER_MADE)
        .any(|known| name.eq_ignore_ascii_case(known));
        if surveyed {
            continue;
        }
        if name.eq_ignore_ascii_case(slots::TEMP_FILE) {
            versions.slots_temp = true;
        } else if !setup_leftover(&name) {
            versions.others.push(name);
        }
    }
    versions
        .folders
        .sort_unstable_by_key(|folder| folder.version);
    Ok(Some(versions))
}

// The cache files of the tile's world in the game's cache folder `cache`; what else is in it goes to `others`.
fn game_cache(cache: &Path, others: &mut Vec<String>) -> Result<Vec<String>> {
    let mut files = Vec::new();
    for name in listed(cache)?.unwrap_or_default() {
        let path = cache.join(&name);
        refuse_link(&path)?;
        if !(path.is_dir() && name.eq_ignore_ascii_case(tree::GAME_CACHE_DATA)) {
            others.push(format!(r"{}\{name}", tree::GAME_CACHE));
            continue;
        }
        for file in listed(&path)?.unwrap_or_default() {
            if tree::is_game_cache_file(&file) && path.join(&file).is_file() {
                files.push(file);
            } else if !setup_leftover(&file) {
                others.push(format!(
                    r"{}\{}\{file}",
                    tree::GAME_CACHE,
                    tree::GAME_CACHE_DATA
                ));
            }
        }
    }
    Ok(files)
}

// The core's own files in `folder`, a folder it creates inside Retrofit's; anything else in it goes to `others`.
fn written(
    folder: &Path,
    is_ours: impl Fn(&str) -> bool,
    others: &mut Vec<String>,
) -> Result<Vec<String>> {
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    let mut files = Vec::new();
    for file in listed(folder)?.unwrap_or_default() {
        if is_ours(&file) && folder.join(&file).is_file() {
            files.push(file);
        } else if !setup_leftover(&file) {
            others.push(format!(r"{name}\{file}"));
        }
    }
    Ok(files)
}

fn slots_state(path: &Path) -> Result<SlotsState> {
    Ok(match pinned::read_plain(path, slots::MOST_BYTES) {
        Ok(None) => SlotsState::None,
        Ok(Some(bytes)) => match std::str::from_utf8(&bytes) {
            Ok(text) => Slots::parse(text).map_or_else(
                |error| SlotsState::Damaged(error.to_string()),
                SlotsState::Read,
            ),
            Err(_) => SlotsState::Damaged("not UTF-8 text".to_owned()),
        },
        Err(error) if error.kind() == io::ErrorKind::FileTooLarge => {
            SlotsState::Damaged(format!("longer than {} bytes", slots::MOST_BYTES))
        }
        Err(error) => {
            return Err(error).with_context(|| format!("{} could not be read", path.display()));
        }
    })
}

fn version_folder(folder: &Path, version: Version) -> Result<VersionFolder> {
    let names = listed(folder)?.unwrap_or_default();
    let known = |name: &str| {
        name.eq_ignore_ascii_case(layout::CORE_FILE)
            || layout::RUN_FILES
                .iter()
                .any(|made| name.eq_ignore_ascii_case(made))
    };
    Ok(VersionFolder {
        version,
        core: digest_if_there(&folder.join(layout::CORE_FILE))?,
        made: layout::RUN_FILES
            .into_iter()
            .filter(|file| folder.join(file).is_file())
            .collect(),
        others: names
            .into_iter()
            .filter(|name| !known(name) && !setup_leftover(name))
            .collect(),
    })
}

fn other_dlls(modules: &Path) -> Result<Vec<String>> {
    let names = listed(modules)?.unwrap_or_default();
    Ok(names
        .into_iter()
        .filter(|name| {
            let is_dll = Path::new(name)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("dll"));
            is_dll && !name.eq_ignore_ascii_case("retrofit.dll") && modules.join(name).is_file()
        })
        .collect())
}
