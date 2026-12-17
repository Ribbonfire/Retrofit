//! Install, update, repair and take over share one plan: each step is added only where the folder needs it.

use std::cmp::Ordering;

use retrofit_update::layout;
use retrofit_update::slots::{Slot, Slots};

use super::owned::{changed_folders_note, folder_steps, gave_way, owned_folders, owns_core};
use super::{Payload, Plan, Refusal, Step};
use crate::record::{Entry, Name, Record};
use crate::survey::{SlotsState, Survey};
use crate::tree;
use crate::version_info::Identity;

pub fn install<'a>(
    survey: &Survey,
    payload: &Payload<'a>,
    take_over: bool,
) -> Result<Plan<'a>, Refusal> {
    if payload.dll.data.is_empty() || payload.core.data.is_empty() {
        return Err(Refusal::NoPayload);
    }
    let recorded = survey.recorded();
    let owns = |name: Name, sha256: &str| recorded.is_some_and(|record| record.owns(name, sha256));
    let mut changes = Vec::new();
    let mut entries = Vec::new();
    let mut notes = Vec::new();

    if !survey.modules || recorded.is_some_and(Record::made_modules) {
        entries.push(Entry::MadeModules);
    }

    let original_is_runtime = survey
        .original
        .as_ref()
        .map(|original| original.identity == Identity::Microsoft);
    let Some(slot) = &survey.slot else {
        return Err(Refusal::NoRuntime);
    };
    match &slot.identity {
        Identity::Microsoft => {
            let proxy = payload.proxy.as_ref().ok_or(Refusal::NoInjector)?;
            if original_is_runtime == Some(false) {
                return Err(Refusal::StrangeOriginal);
            }
            changes.push(Step::MoveOriginal);
            changes.push(Step::Write(Name::Slot, proxy.data));
            entries.push(Entry::MovedOriginal);
            entries.push(written(Name::Slot, &proxy.sha256));
        }
        Identity::Injector => {
            if original_is_runtime != Some(true) {
                return Err(Refusal::InjectorWithoutRuntime);
            }
            // Ours when the record names it, or when it is byte for byte the proxy this setup carries.
            let ours = owns(Name::Slot, &slot.sha256)
                || payload
                    .proxy
                    .as_ref()
                    .is_some_and(|proxy| proxy.sha256 == slot.sha256);
            if ours {
                entries.push(Entry::MovedOriginal);
                match &payload.proxy {
                    Some(proxy) if proxy.sha256 != slot.sha256 => {
                        changes.push(Step::Write(Name::Slot, proxy.data));
                        entries.push(written(Name::Slot, &proxy.sha256));
                    }
                    _ => entries.push(written(Name::Slot, &slot.sha256)),
                }
            } else {
                notes.push("SM-DLL-Injector was here already; it is left as it is.".to_owned());
            }
        }
        Identity::Other(product) => notes.push(format!(
            "Another loader holds vcruntime140_1.dll ({}); it is left as it is. Retrofit loads only if it loads \
             the DLLs in DLLModules.",
            product.as_deref().unwrap_or("no name in its version resource")
        )),
    }

    let dll_change = match &survey.dll {
        Some(current) if *current == payload.dll.sha256 => None,
        Some(current) if owns(Name::Dll, current) || take_over => {
            Some(Step::Write(Name::Dll, payload.dll.data))
        }
        Some(_) => return Err(Refusal::NotWrittenBySetup),
        None => Some(Step::Write(Name::Dll, payload.dll.data)),
    };
    // The core and slots.txt go before the loader: a loader that finds no slots.txt stays off and logs why.
    let core = install_core(survey, payload, take_over)?;
    changes.extend(core.changes);
    notes.extend(core.notes);
    entries.push(written(Name::Core(payload.version), &payload.core.sha256));
    changes.extend(dll_change);
    entries.push(written(Name::Dll, &payload.dll.sha256));

    if survey.ini {
        if let Some(sha256) = recorded.and_then(|record| record.wrote(Name::Ini)) {
            entries.push(written(Name::Ini, sha256));
        }
        notes.push("retrofit.ini is kept: the settings in it stay as they are.".to_owned());
    } else if let Some(settings) = &survey.vsrcore.settings {
        changes.push(Step::CarrySettings(settings.bytes.clone()));
        entries.push(written(Name::Ini, &settings.sha256));
    } else {
        changes.push(Step::Write(Name::Ini, payload.ini.data));
        entries.push(written(Name::Ini, &payload.ini.sha256));
    }

    if survey.licences.as_deref() != Some(payload.licences.sha256.as_str()) {
        changes.push(Step::Write(Name::Licences, payload.licences.data));
    }

    // A test build's notice is written whole, and a release setup removes one; the file is Retrofit's by its name.
    match (&payload.test_notice, &survey.test_notice) {
        (Some(notice), current) => {
            if current.as_deref() != Some(notice.sha256.as_str()) {
                changes.push(Step::Write(Name::TestNotice, notice.data));
            }
            entries.push(written(Name::TestNotice, &notice.sha256));
        }
        (None, Some(_)) => changes.push(Step::Delete(tree::TEST_NOTICE.to_owned())),
        (None, None) => {}
    }

    if !survey.vsrcore.is_empty() {
        changes.extend(survey.vsrcore.files.iter().cloned().map(Step::Delete));
        notes.push(vsrcore_note(survey));
    }
    changes.extend(core.retire);

    // Files the previous record owned that the new one will not. The interim record keeps them, in case the run stops
    // before it replaces those files.
    let before: Vec<Entry> = recorded.map_or_else(Vec::new, |record| {
        record
            .owned()
            .into_iter()
            .filter(|&(name, sha256)| !entries.contains(&written(name, sha256)))
            .map(|(name, sha256)| Entry::Before {
                name,
                sha256: sha256.to_owned(),
            })
            .collect()
    });
    let record = |complete| Record {
        version: payload.version,
        complete,
        entries: if complete {
            entries.clone()
        } else {
            entries.iter().chain(&before).cloned().collect()
        },
    };
    let mut steps = Vec::new();
    if !survey.modules {
        steps.push(Step::MakeFolder(Name::Modules.relative().into_owned()));
    }
    // The record lives in Retrofit's folder, so the folder comes first.
    if survey.versions.is_none() {
        steps.push(Step::MakeFolder(tree::FOLDER.to_owned()));
    }
    steps.push(Step::WriteRecord(record(false)));
    steps.extend(changes);
    steps.push(Step::WriteRecord(record(true)));
    steps.extend(core.remove);
    steps.extend(
        survey
            .vsrcore
            .folders
            .iter()
            .cloned()
            .map(Step::RemoveFolder),
    );
    Ok(Plan { steps, notes })
}

// What the install does with VSRCore, in words.
fn vsrcore_note(survey: &Survey) -> String {
    let settings = match (&survey.vsrcore.settings, survey.ini) {
        (Some(_), false) => " Its settings become Retrofit's.",
        (Some(_), true) => " Retrofit's own settings stay; VSRCore's go with it.",
        (None, _) => "",
    };
    format!(
        "VSRCore, Retrofit's former name, is removed: its loader beside Retrofit's would hook the \
         game twice.{settings}"
    )
}

// What Retrofit's folder needs for the loader to run this setup's version.
struct CoreChanges<'a> {
    changes: Vec<Step<'a>>,
    /// Files of versions slots.txt no longer names, deleted once slots.txt is written.
    retire: Vec<Step<'a>>,
    /// Their folders, removed at the end.
    remove: Vec<Step<'a>>,
    notes: Vec<String>,
}

fn install_core<'a>(
    survey: &Survey,
    payload: &Payload<'a>,
    take_over: bool,
) -> Result<CoreChanges<'a>, Refusal> {
    let version = payload.version;
    let new = Slot {
        version,
        sha256: payload.core.sha256.clone(),
    };
    let mut core = CoreChanges {
        changes: Vec::new(),
        retire: Vec::new(),
        remove: Vec::new(),
        notes: Vec::new(),
    };
    let folder = survey.version_folder(version);
    if folder.is_none() {
        core.changes
            .push(Step::MakeFolder(tree::version_folder(version)));
    }
    match folder.and_then(|folder| folder.core.as_deref()) {
        Some(current) if current == new.sha256 => {}
        Some(current)
            if take_over
                || owns_core(survey, version, current)
                || folder.is_some_and(|folder| gave_way(survey, folder)) =>
        {
            core.changes
                .push(Step::Write(Name::Core(version), payload.core.data));
        }
        Some(_) => return Err(Refusal::NotWrittenBySetup),
        None => core
            .changes
            .push(Step::Write(Name::Core(version), payload.core.data)),
    }

    let old = survey.slots();
    // Switching between a test build and a release starts slots.txt afresh, and the other kind's core stays off without
    // an update check: it is neither a version to fall back to nor one whose number counts.
    let same_kind = holds_test_build(survey) == payload.test_notice.is_some();
    let slots = match old {
        Some(old) if same_kind => next_slots(old, new, has_run(survey, old)),
        _ => Slots::installed(new),
    };
    if let Some(SlotsState::Damaged(why)) = survey.versions.as_ref().map(|versions| &versions.slots)
    {
        core.notes.push(format!(
            "{} could not be read ({why}); it is written again, so Retrofit {version} runs.",
            tree::SLOTS
        ));
    }
    let moved = old.is_some_and(|old| old.current.version != version || !same_kind);
    if let Some(folder) = folder.filter(|_| moved) {
        // A version installed over another starts clean, or files left by an earlier run of it would decide its first
        // start.
        if folder.made.contains(&layout::CRASH_MARKER_FILE) {
            core.notes.push(format!(
                "The crash marker Retrofit {version} left here before is deleted, so it is tried again."
            ));
        }
        core.changes
            .extend((folder.made.iter()).map(|file| Step::Delete(tree::in_version(version, file))));
    } else if folder.is_some_and(|folder| folder.made.contains(&layout::CRASH_MARKER_FILE)) {
        core.notes.push(format!(
            "{} is there: Retrofit stays off until it is deleted. Send it and retrofit.log to the author, then delete \
             it.",
            tree::in_version(version, layout::CRASH_MARKER_FILE)
        ));
    }
    if !moved && folder.is_some_and(|folder| folder.made.contains(&layout::STARTING_FILE)) {
        // Restart the trial: whatever kept the game from reaching its menu may be what this setup run repairs.
        core.changes.push(Step::Delete(tree::in_version(
            version,
            layout::STARTING_FILE,
        )));
    }
    if let Some(old) = old.filter(|_| same_kind) {
        core.notes.extend(slots_note(old, &slots));
    }
    if old != Some(&slots) {
        core.changes.push(Step::WriteSlots(slots.clone()));
    }

    let kept = [Some(&slots.current), slots.previous.as_ref()];
    let mut left = Vec::new();
    for folder in owned_folders(survey) {
        if kept
            .iter()
            .flatten()
            .any(|slot| slot.version == folder.version)
        {
            continue;
        }
        match folder_steps(survey, folder, take_over) {
            Some((files, remove)) => {
                core.retire.extend(files);
                core.remove.push(remove);
            }
            None => left.push(folder.version.to_string()),
        }
    }
    if !left.is_empty() {
        core.notes.push(changed_folders_note(&left));
    }
    Ok(core)
}

// A test build is recognised by its notice, or by the record if the player deleted the notice. An interrupted run's
// record does not count: it names the notice before slots.txt is written.
fn holds_test_build(survey: &Survey) -> bool {
    let recorded = (survey.recorded())
        .is_some_and(|record| record.complete && record.wrote(Name::TestNotice).is_some());
    survey.test_notice.is_some() || recorded
}

// Whether the version `old` runs is one to fall back to: it has started here and is not on trial, either because it
// passed its trial or because, with no version before it, it never had one.
fn has_run(survey: &Survey, old: &Slots) -> bool {
    let on_trial = (survey.versions.iter())
        .flat_map(|versions| &versions.folders)
        .any(|folder| {
            folder.version == old.current.version && folder.made.contains(&layout::STARTING_FILE)
        });
    !old.fresh && !on_trial
}

// slots.txt after this setup's version is installed over `old`. A newer version gets the old one as its fallback,
// the way the updater stages an update; the same version keeps its place, restarting its trial if it was on one; an
// older version runs as on a first install. `highest` never drops, so an update never brings back a version the
// player rolled back from.
fn next_slots(old: &Slots, new: Slot, has_run: bool) -> Slots {
    let highest = old.highest.max(new.version);
    match new.version.cmp(&old.current.version) {
        Ordering::Equal => Slots {
            current: new,
            fresh: !has_run,
            ..old.clone()
        },
        Ordering::Greater => Slots {
            // Only a version that has proven it runs here is worth falling back to.
            previous: if has_run {
                Some(old.current.clone())
            } else {
                old.previous.clone()
            },
            current: new,
            fresh: true,
            highest,
            checked: old.checked,
        },
        Ordering::Less => Slots {
            current: new,
            fresh: false,
            previous: None,
            highest,
            checked: old.checked,
        },
    }
}

fn slots_note(old: &Slots, new: &Slots) -> Option<String> {
    match new.current.version.cmp(&old.current.version) {
        Ordering::Equal => None,
        Ordering::Greater => new.previous.as_ref().map(|previous| {
            format!(
                "If Retrofit {} fails, Retrofit goes back to {}.",
                new.current.version, previous.version
            )
        }),
        Ordering::Less => Some(format!(
            "Retrofit {} is replaced by the older {}. Updates skip the versions up to {}; a newer one still applies.",
            old.current.version, new.current.version, new.highest
        )),
    }
}

fn written(name: Name, sha256: &str) -> Entry {
    Entry::Wrote {
        name,
        sha256: sha256.to_owned(),
    }
}
