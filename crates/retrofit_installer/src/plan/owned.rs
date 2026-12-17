//! Which version folders are Retrofit's own, and the steps that delete one.

use retrofit_update::layout;
use retrofit_update::slots::Slots;
use retrofit_update::version::Version;

use super::Step;
use crate::record::Name;
use crate::survey::{Survey, VersionFolder};
use crate::tree;

// Whether the core of `version` with these bytes is Retrofit's own, that is, named by the record or slots.txt.
pub fn owns_core(survey: &Survey, version: Version, sha256: &str) -> bool {
    let recorded = survey
        .recorded()
        .is_some_and(|record| record.owns(Name::Core(version), sha256));
    let named = survey.slots().is_some_and(|slots| {
        [Some(&slots.current), slots.previous.as_ref()]
            .into_iter()
            .flatten()
            .any(|slot| slot.version == version && slot.sha256 == sha256)
    });
    recorded || named
}

// Whether slots.txt or the record names `version`.
fn is_named(survey: &Survey, version: Version) -> bool {
    let recorded = survey.recorded().is_some_and(|record| {
        record
            .owned()
            .iter()
            .any(|&(name, _)| name == Name::Core(version))
    });
    recorded || (survey.slots()).is_some_and(|slots| in_slots(slots, version))
}

fn in_slots(slots: &Slots, version: Version) -> bool {
    [Some(&slots.current), slots.previous.as_ref()]
        .into_iter()
        .flatten()
        .any(|slot| slot.version == version)
}

// Whether `folder` holds a version Retrofit rolled back from: slots.txt no longer names it, and the crash marker
// (`layout::CRASH_MARKER_FILE`), left by its core or by Retrofit when it dropped the version, shows whose it is. The
// record may still name it if a setup installed that version.
pub fn gave_way(survey: &Survey, folder: &VersionFolder) -> bool {
    let named = match survey.slots() {
        Some(slots) => in_slots(slots, folder.version),
        None => is_named(survey, folder.version),
    };
    folder.made.contains(&layout::CRASH_MARKER_FILE) && !named
}

// The version folders that are Retrofit's; any other folder there was put there by someone else.
pub fn owned_folders(survey: &Survey) -> Vec<&VersionFolder> {
    survey
        .versions
        .iter()
        .flat_map(|versions| &versions.folders)
        .filter(|folder| is_named(survey, folder.version) || gave_way(survey, folder))
        .collect()
}

// The steps that delete a version folder: its files, then the folder itself at the end. `None` when its core holds
// bytes neither the record nor slots.txt names, Retrofit did not roll back from it, and the player is not taking this
// copy over.
pub fn folder_steps<'a>(
    survey: &Survey,
    folder: &VersionFolder,
    take_over: bool,
) -> Option<(Vec<Step<'a>>, Step<'a>)> {
    let version = folder.version;
    let ours = folder.core.as_deref().is_none_or(|sha256| {
        take_over || owns_core(survey, version, sha256) || gave_way(survey, folder)
    });
    if !ours {
        return None;
    }
    let mut files: Vec<Step<'a>> = folder
        .core
        .iter()
        .map(|_| Step::Delete(Name::Core(version).relative().into_owned()))
        .collect();
    files.extend(
        folder
            .made
            .iter()
            .map(|file| Step::Delete(tree::in_version(version, file))),
    );
    Some((files, Step::RemoveFolder(tree::version_folder(version))))
}

pub fn changed_folders_note(versions: &[String]) -> String {
    format!(
        "Left in {}, as their core was changed after it was written: {}.",
        tree::FOLDER,
        versions.join(", ")
    )
}
