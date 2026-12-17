//! Works out what an action changes in `Release`, from a survey alone. The result is a list of steps ending in the
//! new record, or a refusal that says what is wrong and how to fix it. Nothing here touches the disk.
//!
//! Every branch keeps one rule: a file is replaced or deleted only when this setup wrote it (its bytes match the
//! record, or slots.txt for a version's core) or when the player chose to take over a copy installed by hand. These
//! go by name instead:
//! - at uninstall, Retrofit's settings and the files the core writes, the way ReShade's setup deletes its own ini
//!   and log;
//! - the folder of a version Retrofit rolled back from, recognised by the crash marker in it;
//! - a test build's notice, even when the setup installing over it carries none;
//! - the licence text;
//! - VSRCore, which an install replaces.

mod install;
mod owned;
mod uninstall;

use std::fmt;

use anyhow::Result;
use retrofit_update::sha256;
use retrofit_update::slots::Slots;
use retrofit_update::version::Version;

use crate::record::{self, Name, Record};
use crate::survey::Survey;
use crate::tree;

/// Bytes the setup carries, with their SHA-256.
#[derive(Clone, Debug)]
pub struct Bytes<'a> {
    pub data: &'a [u8],
    pub sha256: String,
}

impl<'a> Bytes<'a> {
    pub fn new(data: &'a [u8]) -> Result<Self> {
        Ok(Self {
            data,
            sha256: sha256::hex_digest(data)?,
        })
    }
}

/// What the setup installs: Retrofit's loader (`dll`), its core, the default settings, the licences of the code in
/// them, SM-DLL-Injector if the setup carries it, and on a test build the notice naming its recipient
/// (`retrofit_update::test_build`).
#[derive(Clone, Debug)]
pub struct Payload<'a> {
    pub version: Version,
    pub dll: Bytes<'a>,
    pub core: Bytes<'a>,
    pub ini: Bytes<'a>,
    pub licences: Bytes<'a>,
    pub proxy: Option<Bytes<'a>>,
    pub test_notice: Option<Bytes<'a>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Install, update or repair: whichever the folder needs.
    Install,
    /// Install over a Retrofit this setup did not write, keeping its settings.
    TakeOver,
    Uninstall,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step<'a> {
    /// Creates a folder in `Release`, given by relative path. It stays pinned from then on, like the folders that
    /// already existed.
    MakeFolder(String),
    WriteRecord(Record),
    /// Copies the game's runtime from the slot to `vcruntime140_1_.dll`, replacing any copy a Steam verify left
    /// behind. The slot keeps the runtime until SM-DLL-Injector is written over it.
    MoveOriginal,
    Write(Name, &'a [u8]),
    /// Writes VSRCore's settings as Retrofit's ([`Name::Ini`]).
    CarrySettings(Vec<u8>),
    WriteSlots(Slots),
    /// Deletes a file in `Release`, given by relative path.
    Delete(String),
    /// Deletes files Retrofit keeps in a folder of its own, named relative to that folder. Counts as one change
    /// however many files there are.
    DeleteFiles {
        folder: String,
        files: Vec<String>,
    },
    /// Moves `vcruntime140_1_.dll` back into the slot, replacing the injector.
    RestoreOriginal,
    DeleteRecord,
    /// Removes a folder if it is empty by then. Past this step the files deleted before it can no longer be
    /// restored, so these steps come last.
    RemoveFolder(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan<'a> {
    pub steps: Vec<Step<'a>>,
    /// What is left alone or done beyond the obvious, and why. Shown to the player.
    pub notes: Vec<String>,
}

impl Plan<'_> {
    /// The steps that change the game's or the mod's files, in words. Empty when the folder already holds what the
    /// action wants and only the record would be written.
    pub fn changes(&self) -> Vec<String> {
        self.steps
            .iter()
            .filter(|step| step.is_change())
            .map(Step::describe)
            .collect()
    }
}

impl Step<'_> {
    /// Whether the step changes the game's or the mod's files, rather than only the setup's record.
    pub fn is_change(&self) -> bool {
        !matches!(self, Self::WriteRecord(_) | Self::DeleteRecord)
    }

    /// The step in words, as the window lists it and errors name it: "write DLLModules\retrofit.dll".
    pub fn describe(&self) -> String {
        match self {
            Self::MakeFolder(relative) => format!("make the {relative} folder"),
            Self::WriteRecord(_) => format!("write the setup's record, {}", record::FILE),
            Self::MoveOriginal => format!(
                "copy the game's {} to {}",
                Name::Slot.relative(),
                Name::Original.relative()
            ),
            Self::Write(Name::Slot, _) => {
                format!("write SM-DLL-Injector as {}", Name::Slot.relative())
            }
            Self::Write(name, _) => format!("write {}", name.relative()),
            Self::CarrySettings(_) => {
                format!("write VSRCore's settings as {}", Name::Ini.relative())
            }
            Self::WriteSlots(_) => format!("write {}", tree::SLOTS),
            Self::Delete(relative) => format!("delete {relative}"),
            Self::DeleteFiles { folder, .. } => format!("delete what Retrofit keeps in {folder}"),
            Self::RestoreOriginal => format!("put the game's {} back", Name::Slot.relative()),
            Self::DeleteRecord => format!("delete the setup's record, {}", record::FILE),
            Self::RemoveFolder(relative) => format!("remove {relative} if nothing else is in it"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The setup was built without Retrofit inside it.
    NoPayload,
    /// The game has no loader and the setup carries none.
    NoInjector,
    /// The slot is empty: the game's own runtime is missing.
    NoRuntime,
    /// SM-DLL-Injector is in the slot, but the runtime it forwards to is not beside it.
    InjectorWithoutRuntime,
    /// `vcruntime140_1_.dll` is there and is not Microsoft's runtime.
    StrangeOriginal,
    /// retrofit.dll, or the core of this setup's version, is there and this setup did not write it.
    NotWrittenBySetup,
    /// Uninstall without a readable record: `None` when there is no record, otherwise why it does not read.
    NothingRecorded(Option<String>),
}

const VERIFY: &str =
    "verify the game's files in Steam (Properties, Installed Files), then run this setup again";

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoPayload => write!(
                f,
                "This setup was built without Retrofit inside it. Download the release build of the setup."
            ),
            Self::NoInjector => write!(
                f,
                "The game has no mod loader, and this setup carries none: install SM-DLL-Injector first."
            ),
            Self::NoRuntime => write!(f, "The game's vcruntime140_1.dll is missing: {VERIFY}."),
            Self::InjectorWithoutRuntime => write!(
                f,
                "SM-DLL-Injector is in the game folder, but the game's own runtime it needs \
                 (vcruntime140_1_.dll) is missing: {VERIFY}."
            ),
            Self::StrangeOriginal => write!(
                f,
                "vcruntime140_1_.dll in the game folder is not Microsoft's runtime, so this setup leaves the \
                 loader alone: {VERIFY}."
            ),
            Self::NotWrittenBySetup => write!(
                f,
                "Retrofit is in DLLModules already, put there or changed without this setup, so it is left alone. \
                 Choose \"Take over this copy\" to replace its files; its settings stay."
            ),
            Self::NothingRecorded(None) => write!(
                f,
                "This setup did not install Retrofit here, so it removes nothing: it only removes what it wrote."
            ),
            Self::NothingRecorded(Some(why)) => write!(
                f,
                "This setup's record of what it installed is damaged ({why}), so Uninstall would not know what to \
                 remove. Repair or \"Take over this copy\", whichever is offered, writes the record again; Uninstall works after \
                 that."
            ),
        }
    }
}

/// The plan for `action` in the folder `survey` describes.
pub fn plan<'a>(
    survey: &Survey,
    payload: &Payload<'a>,
    action: Action,
) -> Result<Plan<'a>, Refusal> {
    match action {
        Action::Install => install::install(survey, payload, false),
        Action::TakeOver => install::install(survey, payload, true),
        Action::Uninstall => uninstall::uninstall(survey),
    }
}
