//! The setup's first page: the state of the game folder and the actions the setup offers there.

use std::path::Path;

use retrofit_installer::noted;
use retrofit_installer::plan::{self, Action, Payload, Plan, Refusal};
use retrofit_installer::survey::{RecordState, Survey};
use retrofit_installer::version_info::Identity;
use retrofit_update::version::Version;

use super::*;

/// Builds the status page for `folder`. `elevated` means the setup runs as administrator; `subscription` is the
/// Workshop item state for a build bound to one.
pub fn status(
    folder: &Path,
    survey: &Survey,
    payload: &Payload<'_>,
    elevated: bool,
    subscription: Option<Subscription>,
) -> Page {
    let version = payload.version;
    let install = plan::plan(survey, payload, Action::Install);
    let take_over = matches!(install, Err(Refusal::NotWrittenBySetup))
        .then(|| plan::plan(survey, payload, Action::TakeOver));
    let uninstall = plan::plan(survey, payload, Action::Uninstall);

    let mut rows = vec![
        Row {
            label: "Scrap Mechanic",
            value: folder.display().to_string(),
            state: Some(State::Found),
        },
        Row {
            label: "Mod loader",
            value: loader(survey, payload),
            state: loader_state(survey, payload, install.is_ok()),
        },
        Row {
            label: "Retrofit",
            value: installed(survey),
            state: installed_state(survey, version, install.as_ref().ok()),
        },
    ];
    let mut paragraphs = Vec::new();
    // Files with a dedicated note are named there, not in this list.
    let unnoted: Vec<&str> = survey
        .other_dlls
        .iter()
        .map(String::as_str)
        .filter(|name| {
            !noted::NOTED_FILES
                .iter()
                .any(|(file, _)| file.eq_ignore_ascii_case(name))
        })
        .collect();
    if !unnoted.is_empty() {
        paragraphs.push(format!("Other mods in DLLModules: {}.", unnoted.join(", ")));
    }
    paragraphs.extend(survey.notes.iter().map(|note| sentence(note)));

    let mut notice = None;
    let mut commands = Vec::new();
    let mut tab = INSTALL;
    match (&install, &take_over) {
        (Ok(plan), _) => {
            let label = install_label(survey, version, plan);
            if label == Some(REPAIR) && matches!(survey.record, RecordState::Read(_)) {
                paragraphs.push(
                    "Some files this setup wrote are missing or were changed since: a Steam file check or a \
                     game update does that. Repair writes them again."
                        .to_owned(),
                );
            }
            match label {
                Some(label) => {
                    if matches!(label, UPDATE | REPAIR) {
                        tab = label;
                    }
                    commands.push(running_plan(Choice::Run(Action::Install), label, plan));
                }
                None if uninstall.is_ok() => tab = UNINSTALL,
                None => {}
            }
        }
        (Err(refusal), Some(Ok(plan))) => {
            paragraphs.push(refusal.to_string());
            commands.push(running_plan(
                Choice::Run(Action::TakeOver),
                "Take over this copy",
                plan,
            ));
        }
        (Err(refusal), _) => notice = Some(refusal.to_string()),
    }
    if let Some(subscription) = subscription {
        rows.push(item_row(subscription.state));
        if !subscription.state.counts() {
            paragraphs.push(item_needed(subscription, elevated));
            // Retrofit is in place with nothing to install, so subscribing is the only step left.
            if install.is_ok() && commands.is_empty() && !elevated {
                tab = SUBSCRIBE;
                commands.push(plain_command(Choice::Subscribe, SUBSCRIBE_ON_STEAM));
            }
        }
    }
    match &uninstall {
        Ok(plan) => commands.push(running_plan(
            Choice::Run(Action::Uninstall),
            UNINSTALL,
            plan,
        )),
        Err(refusal @ Refusal::NothingRecorded(Some(_))) => paragraphs.push(refusal.to_string()),
        Err(_) => {}
    }

    Page {
        tab: Tab::on(tab),
        lead: lead(survey, version, install.as_ref().ok()),
        notice,
        rows,
        paragraphs,
        commands,
        credit: credit(payload, elevated),
    }
}

// Compares the setup's version with the installed one. The installed version is the one slots.txt runs, which the
// updater may have moved past the version this setup recorded.
fn compared(survey: &Survey, version: Version) -> Option<(Version, std::cmp::Ordering)> {
    survey
        .installed_version()
        .map(|installed| (installed, version.cmp(&installed)))
}

fn lead(survey: &Survey, version: Version, install: Option<&Plan<'_>>) -> String {
    let compared = compared(survey, version);
    match &survey.record {
        RecordState::Read(record) if !record.complete => {
            "The last Retrofit setup here was cut short".to_owned()
        }
        RecordState::Read(_) if let Some((installed, std::cmp::Ordering::Less)) = compared => {
            format!("Replace Retrofit {installed} with the older {version}?")
        }
        RecordState::Read(_) if let Some((installed, std::cmp::Ordering::Greater)) = compared => {
            format!("Update Retrofit {installed} to {version}?")
        }
        RecordState::Read(_) if install.is_some_and(|plan| !plan.changes().is_empty()) => {
            format!("Retrofit {version} needs a repair")
        }
        RecordState::Read(_) => format!("Retrofit {version} is installed"),
        RecordState::Damaged(_) => "This setup's record of Retrofit is damaged".to_owned(),
        RecordState::None if survey.dll.is_some() => {
            "Retrofit is here, put there without this setup".to_owned()
        }
        RecordState::None if install.is_none() => "Retrofit cannot be installed here".to_owned(),
        RecordState::None => format!("Install Retrofit {version}?"),
    }
}

// The install command's label, or None when an install would change no file.
fn install_label(survey: &Survey, version: Version, plan: &Plan<'_>) -> Option<&'static str> {
    let ordering = compared(survey, version).map(|(_, ordering)| ordering);
    match &survey.record {
        RecordState::Read(record) if !record.complete => Some("Finish installing"),
        RecordState::Read(_) if ordering == Some(std::cmp::Ordering::Less) => {
            Some("Install the older version")
        }
        RecordState::Read(_) if ordering == Some(std::cmp::Ordering::Greater) => Some(UPDATE),
        RecordState::Read(_) => (!plan.changes().is_empty()).then_some(REPAIR),
        RecordState::Damaged(_) => Some(REPAIR),
        RecordState::None => Some(INSTALL),
    }
}

fn running_plan(choice: Choice, label: &str, plan: &Plan<'_>) -> Command {
    Command {
        choice,
        label: label.to_owned(),
        note: note(plan),
    }
}

/// The note lines under a command that runs `plan`: one per change.
pub fn note(plan: &Plan<'_>) -> Vec<String> {
    let changes = plan.changes();
    if changes.is_empty() {
        vec![NO_CHANGE.to_owned()]
    } else {
        changes.iter().map(|change| capitalized(change)).collect()
    }
}

fn loader(survey: &Survey, payload: &Payload<'_>) -> String {
    match survey.slot.as_ref().map(|slot| &slot.identity) {
        None => "The game's vcruntime140_1.dll is missing".to_owned(),
        Some(Identity::Microsoft) if payload.proxy.is_some() => {
            "None yet (SM-DLL-Injector comes with this setup)".to_owned()
        }
        Some(Identity::Microsoft) => "None".to_owned(),
        Some(Identity::Injector) => "SM-DLL-Injector".to_owned(),
        Some(Identity::Other(Some(product))) => format!(
            "{}, not SM-DLL-Injector (Retrofit loads only if it loads DLLModules)",
            plain(product)
        ),
        Some(Identity::Other(None)) => {
            "An unknown vcruntime140_1.dll (Retrofit loads only if it loads DLLModules)".to_owned()
        }
    }
}

fn installed(survey: &Survey) -> String {
    match &survey.record {
        RecordState::Read(record) if record.complete => format!(
            "{}, installed by this setup",
            survey.installed_version().unwrap_or(record.version)
        ),
        RecordState::Read(record) => format!("{}, its install cut short", record.version),
        RecordState::Damaged(_) => "Installed; this setup's record of it is damaged".to_owned(),
        RecordState::None if survey.dll.is_some() => "Installed without this setup".to_owned(),
        RecordState::None => "Not installed".to_owned(),
    }
}

// The loader row's state: the injector in place, an injector the install will add, or a loader Retrofit cannot load
// through.
fn loader_state(survey: &Survey, payload: &Payload<'_>, installs: bool) -> Option<State> {
    match survey.slot.as_ref().map(|slot| &slot.identity) {
        None => Some(State::Missing),
        Some(Identity::Microsoft) => (installs && payload.proxy.is_some()).then_some(State::Adds),
        Some(Identity::Injector) => Some(State::InPlace),
        Some(Identity::Other(_)) => Some(State::Other),
    }
}

// Retrofit's row state relative to what an install would do. An installed newer version, or a copy placed by hand, gets
// no state word; the headline says what is offered.
fn installed_state(survey: &Survey, version: Version, install: Option<&Plan<'_>>) -> Option<State> {
    let ordering = compared(survey, version).map(|(_, ordering)| ordering);
    match &survey.record {
        RecordState::Read(record) if !record.complete => Some(State::Repair),
        RecordState::Read(_) if ordering == Some(std::cmp::Ordering::Greater) => {
            Some(State::Update)
        }
        RecordState::Read(_) if ordering == Some(std::cmp::Ordering::Less) => None,
        RecordState::Read(_) if install.is_some_and(|plan| !plan.changes().is_empty()) => {
            Some(State::Repair)
        }
        RecordState::Read(_) => Some(State::InPlace),
        RecordState::Damaged(_) => Some(State::Repair),
        RecordState::None if survey.dll.is_some() => None,
        RecordState::None => install.map(|_| State::Adds),
    }
}

// The Workshop item row, from what Steam reports about the item.
fn item_row(state: ItemState) -> Row {
    let (value, state) = match state {
        ItemState::Subscribed => ("Subscribed", State::Found),
        ItemState::Downloading => ("Subscribed, Steam is downloading it", State::Found),
        ItemState::Absent => (NOT_SUBSCRIBED, State::Missing),
        ItemState::Refused => ("Steam's copy is not one this setup accepts", State::Other),
    };
    Row {
        label: WORKSHOP,
        value: value.to_owned(),
        state: Some(state),
    }
}

// Why the item is needed, for a status page where it is missing. A setup running as administrator opens nothing, so
// the address is spelled out.
fn item_needed(subscription: Subscription, elevated: bool) -> String {
    let why = match subscription.state {
        ItemState::Refused => {
            "Retrofit runs only with a Workshop item this setup accepts: unsubscribe and subscribe again, and Steam \
             downloads it afresh"
        }
        _ => "Retrofit runs only while you are subscribed to its Steam Workshop item",
    };
    if elevated {
        format!("{why}. Its page: {}.", web_address(subscription.item))
    } else {
        format!("{why}.")
    }
}

// The injector's credit, when the setup bundles it. As plain text the address drops its scheme so the credit fits on
// one line at the bottom of the panel; the copied page text still has the full address.
fn credit(payload: &Payload<'_>, elevated: bool) -> Option<Credit> {
    let source = if elevated {
        let address = INJECTOR_SOURCE
            .strip_prefix("https://")
            .unwrap_or(INJECTOR_SOURCE);
        Source::Text(format!("source: {address}"))
    } else {
        Source::Link(SOURCE)
    };
    payload.proxy.as_ref().map(|_| Credit {
        text: CREDIT,
        source,
    })
}

// A name written by another program, cut to one short line for display: control characters, line breaks included,
// are dropped.
pub fn plain(name: &str) -> String {
    const LIMIT: usize = 64;
    let mut kept: String = name
        .chars()
        .filter(|c| !c.is_control())
        .take(LIMIT + 1)
        .collect();
    if kept.chars().count() > LIMIT {
        kept = kept.chars().take(LIMIT).chain(['…']).collect();
    }
    kept
}
