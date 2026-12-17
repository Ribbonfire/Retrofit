use std::io;
use std::path::Path;

use retrofit_installer::plan::{Bytes, Payload, Refusal};
use retrofit_installer::record::{Entry, Name, Record};
use retrofit_installer::survey::{
    Found, RecordState, SlotsState, Survey, VersionFolder, Versions, Vsrcore,
};
use retrofit_installer::version_info::Identity;
use retrofit_update::slots::{Slot, Slots};

use super::status::plain;
use super::*;

const DLL: &[u8] = b"retrofit 0.4.0";
const LICENCES: &[u8] = b"the licences";
const INI: &[u8] = b"[retrofit]\r\n";
const PROXY: &[u8] = b"injector";

fn v(text: &str) -> Version {
    text.parse().expect("a version")
}

fn payload() -> Payload<'static> {
    Payload {
        version: v("0.4.0"),
        dll: Bytes::new(DLL).expect("hashed"),
        core: Bytes::new(b"core").expect("hashed"),
        ini: Bytes::new(INI).expect("hashed"),
        licences: Bytes::new(LICENCES).expect("hashed"),
        proxy: Some(Bytes::new(PROXY).expect("hashed")),
        test_notice: None,
    }
}

fn found(identity: Identity, bytes: &[u8]) -> Option<Found> {
    Some(Found {
        identity,
        sha256: Bytes::new(bytes).expect("hashed").sha256,
    })
}

// A freshly installed game: the Microsoft runtime in the loader slot and nothing else.
fn fresh() -> Survey {
    Survey {
        slot: found(Identity::Microsoft, b"runtime"),
        original: None,
        modules: false,
        record: RecordState::None,
        dll: None,
        ini: false,
        test_notice: None,
        licences: None,
        folder_made: Vec::new(),
        vsrcore: Vsrcore::default(),
        versions: None,
        other_dlls: Vec::new(),
        notes: Vec::new(),
    }
}

// The same folder after this setup installed `version`, with its core in Retrofit's folder and slots.txt pointing at
// it.
fn installed_by_setup(version: &str, dll: &[u8]) -> Survey {
    let payload = payload();
    let proxy = payload.proxy.expect("a proxy");
    let dll_sha = Bytes::new(dll).expect("hashed").sha256;
    let version = v(version);
    let core_sha = if version == payload.version {
        payload.core.sha256
    } else {
        Bytes::new(dll).expect("hashed").sha256
    };
    Survey {
        slot: found(Identity::Injector, PROXY),
        original: found(Identity::Microsoft, b"runtime"),
        modules: true,
        record: RecordState::Read(Record {
            version,
            complete: true,
            entries: vec![
                Entry::MadeModules,
                Entry::MovedOriginal,
                Entry::Wrote {
                    name: Name::Slot,
                    sha256: proxy.sha256,
                },
                Entry::Wrote {
                    name: Name::Core(version),
                    sha256: core_sha.clone(),
                },
                Entry::Wrote {
                    name: Name::Dll,
                    sha256: dll_sha.clone(),
                },
                Entry::Wrote {
                    name: Name::Ini,
                    sha256: payload.ini.sha256,
                },
            ],
        }),
        dll: Some(dll_sha),
        ini: true,
        test_notice: None,
        licences: Some(Bytes::new(LICENCES).expect("hashed").sha256),
        folder_made: Vec::new(),
        vsrcore: Vsrcore::default(),
        versions: Some(Versions {
            slots: SlotsState::Read(Slots::installed(Slot {
                version,
                sha256: core_sha.clone(),
            })),
            slots_temp: false,
            folders: vec![VersionFolder {
                version,
                core: Some(core_sha),
                made: Vec::new(),
                others: Vec::new(),
            }],
            game_cache: None,
            pictures: None,
            skin_rends: None,
            others: Vec::new(),
        }),
        other_dlls: Vec::new(),
        notes: Vec::new(),
    }
}

// The note lines for setting up Retrofit's folder for 0.4.0.
const CORE_STEPS: [&str; 3] = [
    r"Make the DLLModules\Retrofit\0.4.0 folder",
    r"Write DLLModules\Retrofit\0.4.0\retrofit_core.dll",
    r"Write DLLModules\Retrofit\slots.txt",
];

fn labels(page: &Page) -> Vec<&str> {
    page.commands
        .iter()
        .map(|command| command.label.as_str())
        .collect()
}

fn value<'a>(page: &'a Page, label: &str) -> Option<&'a str> {
    page.rows
        .iter()
        .find(|row| row.label == label)
        .map(|row| row.value.as_str())
}

fn says(page: &Page, text: &str) -> bool {
    page.paragraphs
        .iter()
        .any(|paragraph| paragraph.contains(text))
}

#[test]
fn a_fresh_game_offers_install_and_lists_each_change() {
    let page = status(
        Path::new(r"D:\Games\Scrap Mechanic"),
        &fresh(),
        &payload(),
        false,
        None,
    );
    assert_eq!(page.lead, "Install Retrofit 0.4.0?");
    assert_eq!(labels(&page), ["Install"]);
    let mut expected = vec![
        "Make the DLLModules folder",
        r"Make the DLLModules\Retrofit folder",
        "Copy the game's vcruntime140_1.dll to vcruntime140_1_.dll",
        "Write SM-DLL-Injector as vcruntime140_1.dll",
    ];
    expected.extend(CORE_STEPS);
    expected.extend([
        r"Write DLLModules\retrofit.dll",
        r"Write DLLModules\Retrofit\retrofit.ini",
        r"Write DLLModules\Retrofit\THIRD_PARTY_NOTICES.txt",
    ]);
    assert_eq!(page.commands[0].note, expected);
    let rows: Vec<(&str, Option<State>)> =
        page.rows.iter().map(|row| (row.label, row.state)).collect();
    assert_eq!(
        rows,
        [
            ("Scrap Mechanic", Some(State::Found)),
            ("Mod loader", Some(State::Adds)),
            ("Retrofit", Some(State::Adds))
        ]
    );
    assert_eq!(
        value(&page, "Scrap Mechanic"),
        Some(r"D:\Games\Scrap Mechanic")
    );
    assert_eq!(
        value(&page, "Mod loader"),
        Some("None yet (SM-DLL-Injector comes with this setup)")
    );
    assert_eq!(value(&page, "Retrofit"), Some("Not installed"));
    assert!(page.paragraphs.is_empty());
    assert_eq!(
        page.credit,
        Some(Credit {
            text: CREDIT,
            source: Source::Link(SOURCE)
        })
    );
    assert_eq!(page.notice, None);
    assert_eq!(page.tab, Tab::on(INSTALL));
    assert_eq!(
        page.summary().as_deref(),
        Some("Install makes 10 changes in the game folder.")
    );
    assert_eq!(page.default_command(), Some(0));
}

#[test]
fn the_summary_counts_each_command_and_names_a_record_only_install() {
    let page = status(
        Path::new("game"),
        &installed_by_setup("0.3.1", b"retrofit 0.3.1"),
        &payload(),
        false,
        None,
    );
    assert_eq!(
        page.summary().as_deref(),
        Some(
            "Update makes 4 changes in the game folder.\nUninstall makes 9 changes in the game folder."
        )
    );
    let mut survey = installed_by_setup("0.4.0", DLL);
    survey.record = RecordState::None;
    let page = status(Path::new("game"), &survey, &payload(), false, None);
    assert_eq!(
        page.summary().as_deref(),
        Some("Install only writes this setup's record.")
    );
    assert_eq!(not_found("x").summary(), None);
}

#[test]
fn the_same_version_installed_offers_only_uninstall_and_enter_closes() {
    let page = status(
        Path::new("game"),
        &installed_by_setup("0.4.0", DLL),
        &payload(),
        false,
        None,
    );
    assert_eq!(page.lead, "Retrofit 0.4.0 is installed");
    assert_eq!(labels(&page), ["Uninstall"]);
    assert_eq!(
        value(&page, "Retrofit"),
        Some("0.4.0, installed by this setup")
    );
    assert_eq!(page.default_command(), None);
}

#[test]
fn an_older_version_is_offered_an_update() {
    let page = status(
        Path::new("game"),
        &installed_by_setup("0.3.1", b"retrofit 0.3.1"),
        &payload(),
        false,
        None,
    );
    assert_eq!(page.lead, "Update Retrofit 0.3.1 to 0.4.0?");
    assert_eq!(labels(&page), ["Update", "Uninstall"]);
    let mut expected = CORE_STEPS.to_vec();
    expected.push(r"Write DLLModules\retrofit.dll");
    assert_eq!(page.commands[0].note, expected);
    assert_eq!(page.default_command(), Some(0));
}

#[test]
fn the_version_the_updater_installed_is_the_one_named() {
    let mut survey = installed_by_setup("0.4.0", DLL);
    let newer = Slot {
        version: v("0.4.1"),
        sha256: Bytes::new(b"core 0.4.1").expect("hashed").sha256,
    };
    let versions = survey.versions.as_mut().expect("Retrofit's folder");
    if let SlotsState::Read(slots) = &mut versions.slots {
        *slots = slots.stage(newer.clone(), true).expect("staged");
    }
    versions.folders.push(VersionFolder {
        version: newer.version,
        core: Some(newer.sha256),
        made: Vec::new(),
        others: Vec::new(),
    });
    let page = status(Path::new("game"), &survey, &payload(), false, None);
    assert_eq!(page.lead, "Replace Retrofit 0.4.1 with the older 0.4.0?");
    assert_eq!(
        value(&page, "Retrofit"),
        Some("0.4.1, installed by this setup")
    );
    assert_eq!(labels(&page), ["Install the older version", "Uninstall"]);
}

#[test]
fn a_loader_steam_put_back_asks_for_a_repair() {
    let mut survey = installed_by_setup("0.4.0", DLL);
    survey.slot = found(Identity::Microsoft, b"runtime");
    let page = status(Path::new("game"), &survey, &payload(), false, None);
    assert_eq!(page.lead, "Retrofit 0.4.0 needs a repair");
    assert_eq!(labels(&page)[0], "Repair");
    assert!(says(&page, "a Steam file check or a game update does that"));
}

#[test]
fn a_cut_short_install_is_finished() {
    let mut survey = installed_by_setup("0.4.0", DLL);
    if let RecordState::Read(record) = &mut survey.record {
        record.complete = false;
    }
    let page = status(Path::new("game"), &survey, &payload(), false, None);
    assert_eq!(page.lead, "The last Retrofit setup here was cut short");
    assert_eq!(labels(&page), ["Finish installing", "Uninstall"]);
}

#[test]
fn a_hand_install_is_offered_a_take_over_and_says_why() {
    let mut survey = fresh();
    survey.slot = found(Identity::Injector, b"someone's injector");
    survey.original = found(Identity::Microsoft, b"runtime");
    survey.modules = true;
    survey.dll = Some(Bytes::new(b"a hand-built retrofit").expect("hashed").sha256);
    survey.ini = true;
    survey.other_dlls = vec!["FastPhysics.dll".to_owned(), "Other.dll".to_owned()];
    survey.notes = vec!["FastPhysics.dll is there: FastPhysics hooks it first".to_owned()];
    let page = status(Path::new("game"), &survey, &payload(), false, None);
    assert_eq!(page.lead, "Retrofit is here, put there without this setup");
    assert_eq!(labels(&page), ["Take over this copy"]);
    assert!(says(&page, &Refusal::NotWrittenBySetup.to_string()));
    // A mod with its own note is named only in that note.
    assert!(says(&page, "Other mods in DLLModules: Other.dll."));
    assert!(says(
        &page,
        "FastPhysics.dll is there: FastPhysics hooks it first."
    ));
    let named = page
        .paragraphs
        .iter()
        .map(|paragraph| paragraph.matches("FastPhysics.dll").count())
        .sum::<usize>();
    assert_eq!(named, 1);
    let mut expected = vec![r"Make the DLLModules\Retrofit folder"];
    expected.extend(CORE_STEPS);
    expected.extend([
        r"Write DLLModules\retrofit.dll",
        r"Write DLLModules\Retrofit\THIRD_PARTY_NOTICES.txt",
    ]);
    assert_eq!(page.commands[0].note, expected);
}

#[test]
fn the_same_bytes_installed_by_hand_are_adopted_without_a_change() {
    let mut survey = installed_by_setup("0.4.0", DLL);
    survey.record = RecordState::None;
    let page = status(Path::new("game"), &survey, &payload(), false, None);
    assert_eq!(labels(&page), ["Install"]);
    assert_eq!(page.commands[0].note, [NO_CHANGE]);
}

#[test]
fn a_damaged_record_offers_a_repair_and_says_why_uninstall_waits() {
    let mut survey = installed_by_setup("0.4.0", DLL);
    survey.record = RecordState::Damaged("line 2: no version".to_owned());
    let page = status(Path::new("game"), &survey, &payload(), false, None);
    assert_eq!(page.lead, "This setup's record of Retrofit is damaged");
    assert_eq!(labels(&page), ["Repair"]);
    assert!(says(&page, "(line 2: no version)"));
}

#[test]
fn a_refusal_warns_and_offers_nothing() {
    let mut survey = fresh();
    survey.slot = None;
    let page = status(Path::new("game"), &survey, &payload(), false, None);
    assert_eq!(page.notice, Some(Refusal::NoRuntime.to_string()));
    assert_eq!(page.lead, "Retrofit cannot be installed here");
    assert!(page.commands.is_empty());
    assert_eq!(page.default_command(), None);
    assert!(page.paragraphs.is_empty());
    assert_eq!(
        value(&page, "Mod loader"),
        Some("The game's vcruntime140_1.dll is missing")
    );
    assert_eq!(page.rows[1].state, Some(State::Missing));
    assert_eq!(page.rows[2].state, None);
}

#[test]
fn a_setup_without_the_injector_credits_nobody() {
    let mut payload = payload();
    payload.proxy = None;
    let mut survey = fresh();
    survey.slot = found(Identity::Injector, b"someone's injector");
    survey.original = found(Identity::Microsoft, b"runtime");
    let page = status(Path::new("game"), &survey, &payload, false, None);
    assert_eq!(page.credit, None);
}

#[test]
fn a_folder_this_account_cannot_write_offers_administrator_and_nothing_else() {
    let failure = Failure {
        step: r"write DLLModules\retrofit.dll".to_owned(),
        error: io::Error::from(io::ErrorKind::PermissionDenied),
        not_rolled_back: Vec::new(),
    };
    let page = failed(INSTALL, Action::Install, &failure, Remedy::Elevate);
    assert_eq!(page.lead, "Retrofit could not be installed");
    assert_eq!(page.tab, Tab::on(INSTALL));
    assert_eq!(page.commands[0].choice, Choice::Elevate);
    assert_eq!(page.commands.len(), 1);
    assert_eq!(page.notice, Some(failure.to_string()));
    assert!(page.paragraphs.is_empty());
}

#[test]
fn every_other_failure_offers_another_try_with_what_to_do_first() {
    let failure = Failure {
        step: r"write DLLModules\retrofit.dll".to_owned(),
        error: io::Error::from(io::ErrorKind::PermissionDenied),
        not_rolled_back: Vec::new(),
    };
    let hints = [
        (Remedy::CloseGame, Some("Close it, then try again.")),
        (
            Remedy::FreeFile,
            Some("read-only, or another program has it open"),
        ),
        (Remedy::Retry, None),
    ];
    for (remedy, hint) in hints {
        let page = failed(UNINSTALL, Action::Uninstall, &failure, remedy);
        assert_eq!(page.lead, "Retrofit could not be uninstalled");
        assert_eq!(page.tab, Tab::on(UNINSTALL));
        assert_eq!(labels(&page), ["Try again"]);
        assert_eq!(page.commands[0].choice, Choice::Run(Action::Uninstall));
        // Retrying an uninstall takes a click, never Enter.
        assert_eq!(page.default_command(), None);
        assert_eq!(page.notice, Some(failure.to_string()));
        match hint {
            Some(hint) => {
                assert_eq!(page.paragraphs.len(), 1, "{remedy:?}");
                assert!(page.paragraphs[0].contains(hint), "{remedy:?}");
            }
            None => assert!(page.paragraphs.is_empty()),
        }
    }
    let page = failed(INSTALL, Action::Install, &failure, Remedy::Retry);
    assert_eq!(page.default_command(), Some(0));
}

#[test]
fn a_setup_running_as_administrator_shows_the_injector_source_as_text() {
    let page = status(Path::new("game"), &fresh(), &payload(), true, None);
    let credit = page.credit.expect("the injector's credit");
    assert_eq!(credit.text, CREDIT);
    assert_eq!(
        credit.source,
        Source::Text("source: github.com/QuestionableM/SM-DLL-Injector".to_owned())
    );
}

#[test]
fn a_newer_version_installed_is_named_before_it_is_replaced() {
    let page = status(
        Path::new("game"),
        &installed_by_setup("0.10.0", b"retrofit 0.10.0"),
        &payload(),
        false,
        None,
    );
    assert_eq!(page.lead, "Replace Retrofit 0.10.0 with the older 0.4.0?");
    assert_eq!(labels(&page), ["Install the older version", "Uninstall"]);
}

#[test]
fn the_result_carries_the_plan_notes() {
    let notes = ["retrofit.ini is kept: the settings in it stay as they are.".to_owned()];
    let page = done(INSTALL, Action::TakeOver, v("0.4.0"), &notes);
    assert_eq!(page.lead, "Retrofit 0.4.0 is installed");
    assert_eq!(page.paragraphs.last(), Some(&notes[0]));
    assert_eq!(
        page.tab,
        Tab {
            action: INSTALL,
            done: true
        }
    );
    let page = done(UNINSTALL, Action::Uninstall, v("0.4.0"), &[]);
    assert!(page.commands.is_empty());
    assert_eq!(page.tab.action, UNINSTALL);
}

#[test]
fn pages_without_a_game_say_why_as_a_sentence() {
    let page = not_found("no Steam library holds app 387990");
    assert_eq!(
        page.notice.as_deref(),
        Some("No Steam library holds app 387990.")
    );
    assert!(page.paragraphs[0].starts_with("Choose the folder Steam installed the game in"));
    assert_eq!(page.default_command(), Some(0));
    assert_eq!(page.commands[0].choice, Choice::ChooseFolder);
    let page = unreadable("access is denied. (os error 5)");
    assert_eq!(
        page.notice.as_deref(),
        Some("Access is denied. (os error 5).")
    );
    assert!(page.paragraphs.is_empty());
}

#[test]
fn a_foreign_loader_name_shows_as_one_short_line() {
    let mut survey = fresh();
    survey.slot = found(
        Identity::Other(Some(
            "Loader <a href=\"x\">click</a>\r\nsecond line".to_owned(),
        )),
        b"other",
    );
    let page = status(Path::new("game"), &survey, &payload(), false, None);
    assert!(value(&page, "Mod loader").is_some_and(|loader| {
        loader.starts_with("Loader <a href=\"x\">click</a>second line, not SM-DLL-Injector")
    }));
    let long = plain(&"x".repeat(200));
    assert_eq!(long.chars().count(), 65);
    assert!(long.ends_with('…'));
    assert_eq!(plain("Ultimate ASI Loader"), "Ultimate ASI Loader");
}

const ITEM: u64 = 3_800_956_062;
const ADDRESS: &str = "steamcommunity.com/sharedfiles/filedetails/?id=3800956062";

fn item(state: ItemState) -> Option<Subscription> {
    Some(Subscription { item: ITEM, state })
}

fn item_shown(page: &Page) -> Option<(&str, Option<State>)> {
    page.rows
        .iter()
        .find(|row| row.label == WORKSHOP)
        .map(|row| (row.value.as_str(), row.state))
}

#[test]
fn a_build_bound_to_an_item_shows_what_steam_has_of_it() {
    for (state, value, word) in [
        (ItemState::Subscribed, "Subscribed", State::Found),
        (
            ItemState::Downloading,
            "Subscribed, Steam is downloading it",
            State::Found,
        ),
        (ItemState::Absent, NOT_SUBSCRIBED, State::Missing),
        (
            ItemState::Refused,
            "Steam's copy is not one this setup accepts",
            State::Other,
        ),
    ] {
        let page = status(Path::new("game"), &fresh(), &payload(), false, item(state));
        assert_eq!(item_shown(&page), Some((value, Some(word))), "{state:?}");
        assert_eq!(page.rows.len(), 4);
        // The install asks for the item afterwards, so it stays the only command.
        assert_eq!(labels(&page), ["Install"]);
        assert_eq!(
            says(&page, "Retrofit runs only"),
            !state.counts(),
            "{state:?}"
        );
    }
    assert!(says(
        &status(
            Path::new("game"),
            &fresh(),
            &payload(),
            false,
            item(ItemState::Refused)
        ),
        "unsubscribe and subscribe again"
    ));
    let page = status(Path::new("game"), &fresh(), &payload(), false, None);
    assert_eq!(item_shown(&page), None);
}

#[test]
fn an_installed_copy_without_its_item_offers_to_subscribe_and_enter_does_it() {
    let installed = installed_by_setup("0.4.0", DLL);
    let page = status(
        Path::new("game"),
        &installed,
        &payload(),
        false,
        item(ItemState::Absent),
    );
    assert_eq!(labels(&page), [SUBSCRIBE_ON_STEAM, UNINSTALL]);
    assert_eq!(page.commands[0].choice, Choice::Subscribe);
    assert_eq!(page.default_command(), Some(0));
    assert_eq!(page.tab, Tab::on(SUBSCRIBE));
    assert!(!page.waits_for_item());
    let page = status(
        Path::new("game"),
        &installed,
        &payload(),
        false,
        item(ItemState::Subscribed),
    );
    assert_eq!(labels(&page), [UNINSTALL]);
    assert_eq!(page.tab, Tab::on(UNINSTALL));
    // No subscribe command where Retrofit cannot be installed.
    let mut survey = fresh();
    survey.slot = None;
    let page = status(
        Path::new("game"),
        &survey,
        &payload(),
        false,
        item(ItemState::Absent),
    );
    assert!(page.commands.is_empty());
}

#[test]
fn after_an_install_without_the_item_the_setup_asks_for_it_and_waits() {
    let notes = ["retrofit.ini is kept: the settings in it stay as they are.".to_owned()];
    let page = after(
        INSTALL,
        Action::Install,
        v("0.4.0"),
        &notes,
        item(ItemState::Absent),
        false,
    );
    assert_eq!(page.lead, "One more step: subscribe on Steam");
    assert_eq!(page.tab, Tab::on(SUBSCRIBE));
    assert_eq!(labels(&page), [SUBSCRIBE_ON_STEAM, SKIP_FOR_NOW]);
    assert_eq!(page.default_command(), Some(0));
    assert!(page.waits_for_item());
    assert!(says(&page, &notes[0]));
    assert!(page.text().contains(ADDRESS));
    let refused = after(
        INSTALL,
        Action::TakeOver,
        v("0.4.0"),
        &[],
        item(ItemState::Refused),
        false,
    );
    assert!(refused.waits_for_item());
    assert_eq!(labels(&refused), [SUBSCRIBE_ON_STEAM, SKIP_FOR_NOW]);
    // A player with a refused copy is already subscribed, so subscribing alone would change nothing.
    let renew = "unsubscribe on its page and subscribe again";
    assert!(says(&refused, renew));
    assert!(!says(&page, renew));
    assert!(says(&page, "Subscribe on the item's page."));
    for elevated in [false, true] {
        let renewed = subscribe(
            v("0.4.0"),
            Subscription {
                item: ITEM,
                state: ItemState::Refused,
            },
            &[],
            elevated,
        );
        assert!(says(&renewed, renew), "{elevated}");
        assert!(renewed.text().contains(ADDRESS), "{elevated}");
    }
}

#[test]
fn with_the_item_the_end_offers_a_rating_once_and_enter_closes() {
    for state in [ItemState::Subscribed, ItemState::Downloading] {
        let page = after(UPDATE, Action::Install, v("0.4.0"), &[], item(state), false);
        assert_eq!(page.lead, "Retrofit 0.4.0 is installed");
        assert_eq!(
            page.tab,
            Tab {
                action: UPDATE,
                done: true
            }
        );
        assert_eq!(labels(&page), [RATE_ON_STEAM]);
        assert_eq!(page.commands[0].choice, Choice::Rate);
        assert_eq!(page.default_command(), None);
        assert!(!page.waits_for_item());
        assert!(says(&page, "a thumbs up on its page there"));
    }
}

#[test]
fn going_on_without_the_item_says_it_stays_off_and_where_to_subscribe() {
    let page = unsubscribed(v("0.4.0"), ITEM);
    assert_eq!(page.lead, "Retrofit 0.4.0 is installed");
    assert_eq!(
        page.notice.as_deref(),
        Some("It stays off until you subscribe to its Steam Workshop item.")
    );
    assert!(says(&page, ADDRESS));
    assert!(page.commands.is_empty());
    assert_eq!(
        page.tab,
        Tab {
            action: SUBSCRIBE,
            done: true
        }
    );
}

#[test]
fn an_uninstall_says_the_item_stays_and_a_build_without_one_says_nothing() {
    let page = after(
        UNINSTALL,
        Action::Uninstall,
        v("0.4.0"),
        &[],
        item(ItemState::Subscribed),
        false,
    );
    assert!(says(&page, "stays subscribed until you unsubscribe"));
    assert!(page.commands.is_empty());
    let page = after(
        UNINSTALL,
        Action::Uninstall,
        v("0.4.0"),
        &[],
        item(ItemState::Absent),
        false,
    );
    assert_eq!(page, done(UNINSTALL, Action::Uninstall, v("0.4.0"), &[]));
    assert_eq!(
        after(INSTALL, Action::Install, v("0.4.0"), &[], None, false),
        done(INSTALL, Action::Install, v("0.4.0"), &[])
    );
}

#[test]
fn a_setup_running_as_administrator_offers_nothing_that_opens_steam() {
    let opens_steam = |page: &Page| {
        page.commands
            .iter()
            .any(|command| matches!(command.choice, Choice::Subscribe | Choice::Rate))
    };
    let status_page = status(
        Path::new("game"),
        &installed_by_setup("0.4.0", DLL),
        &payload(),
        true,
        item(ItemState::Absent),
    );
    let waiting = after(
        INSTALL,
        Action::Install,
        v("0.4.0"),
        &[],
        item(ItemState::Absent),
        true,
    );
    let end = after(
        INSTALL,
        Action::Install,
        v("0.4.0"),
        &[],
        item(ItemState::Subscribed),
        true,
    );
    for page in [&status_page, &waiting, &end] {
        assert!(!opens_steam(page), "{}", page.lead);
        assert!(page.text().contains(ADDRESS), "{}", page.lead);
    }
    assert_eq!(labels(&waiting), [SKIP_FOR_NOW]);
    assert!(waiting.waits_for_item());
    assert_eq!(waiting.default_command(), None);
}

#[test]
fn text_is_capitalized_and_ends_as_a_sentence() {
    assert_eq!(capitalized("write x"), "Write x");
    assert_eq!(capitalized(""), "");
    assert_eq!(sentence("a.dll is there: b"), "A.dll is there: b.");
    assert_eq!(sentence("done."), "Done.");
}
