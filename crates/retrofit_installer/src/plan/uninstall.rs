//! Uninstall: removes what the record says this setup wrote, and what Retrofit made in its own folder.

use super::owned::{changed_folders_note, folder_steps, owned_folders};
use super::{Plan, Refusal, Step, VERIFY};
use crate::record::Name;
use crate::survey::{Found, RecordState, SlotsState, Survey, Versions};
use crate::tree;
use crate::version_info::Identity;

pub fn uninstall<'a>(survey: &Survey) -> Result<Plan<'a>, Refusal> {
    let recorded = match &survey.record {
        RecordState::Read(record) => record,
        RecordState::None => return Err(Refusal::NothingRecorded(None)),
        RecordState::Damaged(why) => return Err(Refusal::NothingRecorded(Some(why.clone()))),
    };
    let mut steps = Vec::new();
    let mut remove = Vec::new();
    let mut notes = Vec::new();

    let dll_ours = survey
        .dll
        .as_ref()
        .is_none_or(|current| recorded.owns(Name::Dll, current));
    if dll_ours {
        if survey.dll.is_some() {
            steps.push(Step::Delete(Name::Dll.relative().into_owned()));
        }
        if survey.ini {
            steps.push(Step::Delete(Name::Ini.relative().into_owned()));
        }
        if survey.test_notice.is_some() {
            steps.push(Step::Delete(tree::TEST_NOTICE.to_owned()));
        }
        if survey.licences.is_some() {
            steps.push(Step::Delete(tree::LICENCES.to_owned()));
        }
        steps.extend(
            survey
                .folder_made
                .iter()
                .map(|file| Step::Delete(tree::in_folder(file))),
        );
        if let Some(versions) = &survey.versions {
            uninstall_versions(survey, versions, &mut steps, &mut remove, &mut notes);
        }
    } else {
        notes.push(
            "retrofit.dll was replaced after this setup installed it, so it is left, with its settings, its log \
             and its Retrofit folder."
                .to_owned(),
        );
    }

    let slot_ours = survey.slot.as_ref().is_some_and(|slot| {
        slot.identity == Identity::Injector && recorded.owns(Name::Slot, &slot.sha256)
    });
    if slot_ours {
        let mut users = survey.other_dlls.clone();
        if !dll_ours {
            users.push("retrofit.dll".to_owned());
        }
        if !is_runtime(&survey.original) {
            notes.push(format!(
                "SM-DLL-Injector is left: the game's runtime it replaced (vcruntime140_1_.dll) is missing; {VERIFY}."
            ));
        } else if !users.is_empty() {
            notes.push(format!(
                "SM-DLL-Injector is left, because other mods in DLLModules use it: {}.",
                users.join(", ")
            ));
        } else {
            steps.push(Step::RestoreOriginal);
        }
    } else if recorded.moved_original() && is_runtime(&survey.slot) && is_runtime(&survey.original)
    {
        // Steam put the game's runtime back into the slot, so the copy this setup made serves nothing.
        steps.push(Step::Delete(Name::Original.relative().into_owned()));
    } else if recorded.wrote(Name::Slot).is_some() {
        notes.push(
            "vcruntime140_1.dll was changed after this setup wrote it, so it is left.".to_owned(),
        );
    }

    steps.push(Step::DeleteRecord);
    steps.extend(remove);
    if recorded.made_modules() {
        steps.push(Step::RemoveFolder(Name::Modules.relative().into_owned()));
    }
    Ok(Plan { steps, notes })
}

fn is_runtime(file: &Option<Found>) -> bool {
    file.as_ref()
        .is_some_and(|file| file.identity == Identity::Microsoft)
}

// Retrofit's folder goes together with retrofit.dll: the version folders, slots.txt and Retrofit's own files, then
// the folder itself. Anything else in it stays and is listed in the notes.
fn uninstall_versions<'a>(
    survey: &Survey,
    versions: &Versions,
    steps: &mut Vec<Step<'a>>,
    remove: &mut Vec<Step<'a>>,
    notes: &mut Vec<String>,
) {
    let owned = owned_folders(survey);
    let mut changed = Vec::new();
    let mut others = Vec::new();
    for folder in &versions.folders {
        if !owned.contains(&folder) {
            others.push(folder.version.to_string());
            continue;
        }
        match folder_steps(survey, folder, false) {
            Some((files, folder_removal)) => {
                steps.extend(files);
                remove.push(folder_removal);
                others.extend(
                    folder
                        .others
                        .iter()
                        .map(|name| format!(r"{}\{name}", folder.version)),
                );
            }
            None => changed.push(folder.version.to_string()),
        }
    }
    if versions.slots != SlotsState::None {
        steps.push(Step::Delete(tree::SLOTS.to_owned()));
    }
    if versions.slots_temp {
        steps.push(Step::Delete(tree::SLOTS_TEMP.to_owned()));
    }
    for (files, folder) in [
        (&versions.game_cache, tree::game_cache_data_folder()),
        (&versions.pictures, tree::pictures_folder()),
        (&versions.skin_rends, tree::skin_rends_folder()),
    ] {
        let Some(files) = files else { continue };
        if !files.is_empty() {
            steps.push(Step::DeleteFiles {
                folder: folder.clone(),
                files: files.clone(),
            });
        }
        remove.push(Step::RemoveFolder(folder));
    }
    if versions.game_cache.is_some() {
        remove.push(Step::RemoveFolder(tree::game_cache_folder()));
    }
    remove.push(Step::RemoveFolder(tree::FOLDER.to_owned()));
    if !changed.is_empty() {
        notes.push(changed_folders_note(&changed));
    }
    others.extend(versions.others.iter().cloned());
    if !others.is_empty() {
        notes.push(format!(
            "Left in {}, as this setup did not write them: {}.",
            tree::FOLDER,
            others.join(", ")
        ));
    }
}
