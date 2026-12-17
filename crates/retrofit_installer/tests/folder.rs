//! Install, update, take over and uninstall on temporary `Release` folders, each checked against the folder's whole
//! tree before and after. A stand-in reader decides who made a DLL: bytes starting with "MS" are Microsoft's runtime,
//! "INJ" is SM-DLL-Injector, anything else is another loader.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use retrofit_installer::apply::{Progress, apply};
use retrofit_installer::plan::{Action, Bytes, Payload, Plan, Refusal, plan};
use retrofit_installer::record::{self, Name, Record};
use retrofit_installer::survey::{RecordState, Survey};
use retrofit_installer::tree;
use retrofit_installer::version_info::Identity;
use retrofit_testfolder::TestFolder;
use retrofit_update::slots::{Slot, Slots};
use retrofit_update::test_build;
use retrofit_update::version::Version;

const RUNTIME: &[u8] = b"MS runtime 14.42";
const NEWER_RUNTIME: &[u8] = b"MS runtime 14.44";
const PROXY: &[u8] = b"INJ proxy v1.8";
const NEWER_PROXY: &[u8] = b"INJ proxy v1.9";
const FOREIGN_PROXY: &[u8] = b"INJ proxy built by its own installer";
const DLL_040: &[u8] = b"MZ retrofit 0.4.0";
const DLL_041: &[u8] = b"MZ retrofit 0.4.1";
const HAND_DLL: &[u8] = b"MZ retrofit built by hand";
const HAND_CORE: &[u8] = b"MZ retrofit_core built by hand";
const INI: &[u8] = b"enabled=1\r\n";
const PLAYERS_INI: &[u8] = b"enabled=1\r\nphysics_level=keep\r\n";
const LICENCES: &[u8] = b"the licences\r\n";

fn v(text: &str) -> Version {
    text.parse().expect("a version")
}

// Each version's core, told apart by its bytes.
fn core(version: &str) -> &'static [u8] {
    match version {
        "0.4.0" => b"MZ retrofit_core 0.4.0",
        "0.4.1" => b"MZ retrofit_core 0.4.1",
        "0.4.2" => b"MZ retrofit_core 0.4.2",
        _ => b"MZ retrofit_core of another version",
    }
}

fn sha(bytes: &[u8]) -> String {
    Bytes::new(bytes).expect("hashed").sha256
}

fn slot(version: &str) -> Slot {
    Slot {
        version: v(version),
        sha256: sha(core(version)),
    }
}

fn core_path(version: &str) -> String {
    Name::Core(v(version)).relative().into_owned()
}

fn in_version(version: &str, file: &str) -> String {
    tree::in_version(v(version), file)
}

fn identify(path: &Path) -> Identity {
    match std::fs::read(path) {
        Ok(bytes) if bytes.starts_with(b"MS") => Identity::Microsoft,
        Ok(bytes) if bytes.starts_with(b"INJ") => Identity::Injector,
        _ => Identity::Other(None),
    }
}

fn payload(
    version: &'static str,
    dll: &'static [u8],
    proxy: Option<&'static [u8]>,
) -> Payload<'static> {
    Payload {
        version: v(version),
        dll: Bytes::new(dll).expect("hashed"),
        core: Bytes::new(core(version)).expect("hashed"),
        ini: Bytes::new(INI).expect("hashed"),
        licences: Bytes::new(LICENCES).expect("hashed"),
        proxy: proxy.map(|proxy| Bytes::new(proxy).expect("hashed")),
        test_notice: None,
    }
}

fn v040() -> Payload<'static> {
    payload("0.4.0", DLL_040, Some(PROXY))
}

// A game's `Release` folder in the temp folder, removed on drop.
struct Folder {
    top: TestFolder,
    release: PathBuf,
}

impl Folder {
    // The folder as Steam installs the game: the exe, with Microsoft's runtime in the slot.
    fn new(name: &str) -> Self {
        let top = TestFolder::new(name);
        let release = top.join("Scrap Mechanic").join("Release");
        std::fs::create_dir_all(&release).expect("a temp Release folder");
        let folder = Self { top, release };
        folder.write("ScrapMechanic.exe", b"MZ game");
        folder.write(Name::Slot.relative(), RUNTIME);
        folder
    }

    fn path(&self, relative: impl AsRef<str>) -> PathBuf {
        self.release.join(relative.as_ref())
    }

    fn write(&self, relative: impl AsRef<str>, bytes: &[u8]) {
        let path = self.path(relative);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("its folder");
        std::fs::write(path, bytes).expect("written");
    }

    fn read(&self, relative: impl AsRef<str>) -> Option<Vec<u8>> {
        std::fs::read(self.path(relative)).ok()
    }

    // The names directly in DLLModules.
    fn beside_loader(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.path(Name::Modules.relative()))
            .expect("DLLModules listed")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    // What VSRCore's setup and core left behind: SM-DLL-Injector, VSRCore's loader, its folder with the player's
    // settings and two versions, and the log that versions before 0.4.2 kept beside the loader.
    fn to_vsrcore(&self) {
        if self.read(Name::Slot.relative()).as_deref() != Some(PROXY) {
            self.write(Name::Original.relative(), RUNTIME);
            self.write(Name::Slot.relative(), PROXY);
        }
        self.write(r"DLLModules\vsrcore.dll", b"MZ vsrcore 0.5.3");
        self.write(r"DLLModules\vsrcore.log", b"an old log");
        self.write(r"DLLModules\VSRCore\vsrcore.ini", PLAYERS_INI);
        self.write(r"DLLModules\VSRCore\vsrcore-install.txt", b"format 3");
        self.write(r"DLLModules\VSRCore\slots.txt", b"current 0.5.3");
        self.write(
            r"DLLModules\VSRCore\0.5.2\vsrcore_core.dll",
            b"MZ core 0.5.2",
        );
        self.write(
            r"DLLModules\VSRCore\0.5.3\vsrcore_core.dll",
            b"MZ core 0.5.3",
        );
    }

    fn slots(&self) -> Slots {
        let text = self.read(tree::SLOTS).expect("slots.txt");
        Slots::parse(std::str::from_utf8(&text).expect("text")).expect("slots.txt reads")
    }

    // Does what the updater does when it stages `version`: puts its core in its folder and names it in slots.txt.
    fn stage(&self, version: &str) {
        self.write(core_path(version), core(version));
        let staged = self.slots().stage(slot(version), true).expect("staged");
        self.write(tree::SLOTS, staged.to_text().as_bytes());
    }

    // What the loader writes at a staged version's first start, after which the game reaches its main menu.
    fn first_start(&self) {
        let slots = self.slots();
        let started = Slots {
            fresh: false,
            ..slots
        };
        self.write(tree::SLOTS, started.to_text().as_bytes());
    }

    // Every file with its bytes and every folder (as "<path>\"), relative to Release.
    fn tree(&self) -> BTreeMap<String, Vec<u8>> {
        fn walk(root: &Path, folder: &Path, tree: &mut BTreeMap<String, Vec<u8>>) {
            for entry in std::fs::read_dir(folder).expect("listed") {
                let path = entry.expect("an entry").path();
                let relative = path
                    .strip_prefix(root)
                    .expect("inside")
                    .display()
                    .to_string();
                if path.is_dir() {
                    tree.insert(format!("{relative}\\"), Vec::new());
                    walk(root, &path, tree);
                } else {
                    tree.insert(relative, std::fs::read(&path).expect("read"));
                }
            }
        }
        let mut tree = BTreeMap::new();
        walk(&self.release, &self.release, &mut tree);
        tree
    }

    fn survey(&self) -> Survey {
        Survey::with(&self.release, identify).expect("surveyed")
    }

    // Plans and applies `action`, returning the plan's notes on success.
    fn run(&self, payload: &Payload<'_>, action: Action) -> Result<Vec<String>, Refusal> {
        let plan = plan(&self.survey(), payload, action)?;
        apply(&self.release, &plan, |_| {}).expect("applied");
        Ok(plan.notes)
    }

    fn record(&self) -> Record {
        match self.survey().record {
            RecordState::Read(record) => record,
            other => panic!("no record that reads: {other:?}"),
        }
    }
}

fn added(before: &BTreeMap<String, Vec<u8>>, after: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    after
        .iter()
        .filter(|(path, bytes)| before.get(*path) != Some(bytes))
        .map(|(path, _)| path.clone())
        .collect()
}

#[test]
fn a_fresh_install_writes_exactly_what_its_record_names() {
    let folder = Folder::new("fresh");
    let before = folder.tree();
    folder.run(&v040(), Action::Install).expect("installed");
    let after = folder.tree();
    assert_eq!(
        added(&before, &after),
        [
            r"DLLModules\",
            r"DLLModules\Retrofit\",
            r"DLLModules\Retrofit\0.4.0\",
            r"DLLModules\Retrofit\0.4.0\retrofit_core.dll",
            r"DLLModules\Retrofit\THIRD_PARTY_NOTICES.txt",
            r"DLLModules\Retrofit\retrofit-install.txt",
            r"DLLModules\Retrofit\retrofit.ini",
            r"DLLModules\Retrofit\slots.txt",
            r"DLLModules\retrofit.dll",
            "vcruntime140_1.dll",
            "vcruntime140_1_.dll",
        ]
    );
    assert_eq!(folder.read(Name::Slot.relative()).as_deref(), Some(PROXY));
    assert_eq!(
        folder.read(Name::Original.relative()).as_deref(),
        Some(RUNTIME)
    );
    assert_eq!(folder.read(Name::Dll.relative()).as_deref(), Some(DLL_040));
    assert_eq!(
        folder.read(core_path("0.4.0")).as_deref(),
        Some(core("0.4.0"))
    );
    assert_eq!(folder.read(Name::Ini.relative()).as_deref(), Some(INI));
    // The first install runs with no version before it.
    assert_eq!(folder.slots(), Slots::installed(slot("0.4.0")));
    let record = folder.record();
    assert!(record.complete && record.version == v("0.4.0"));
    assert!(record.made_modules() && record.moved_original());
    for name in [Name::Slot, Name::Core(v("0.4.0")), Name::Dll, Name::Ini] {
        let written = folder.read(name.relative()).expect("written");
        assert_eq!(
            record.wrote(name),
            Some(Bytes::new(&written).expect("hashed").sha256.as_str()),
            "{name:?}"
        );
    }
}

// A test build's setup for `recipient`: v040 with the notice it writes beside the settings.
fn test_build_for(recipient: &str) -> Payload<'static> {
    let notice: &'static str = Box::leak(test_build::readme(recipient).into_boxed_str());
    Payload {
        test_notice: Some(Bytes::new(notice.as_bytes()).expect("hashed")),
        ..v040()
    }
}

#[test]
fn a_test_build_writes_its_notice_into_the_record_and_uninstall_takes_it_away() {
    let folder = Folder::new("test-build");
    let before = folder.tree();
    let first = test_build_for("Tester1");
    folder.run(&first, Action::Install).expect("installed");
    let notice = folder.read(tree::TEST_NOTICE).expect("the notice written");
    assert_eq!(
        test_build::recipient(&String::from_utf8_lossy(&notice)).as_deref(),
        Some("Tester1")
    );
    let sha256 = Bytes::new(&notice).expect("hashed").sha256;
    assert_eq!(
        folder.record().wrote(Name::TestNotice),
        Some(sha256.as_str())
    );
    let installed = folder.tree();
    folder
        .run(&first, Action::Install)
        .expect("installed again");
    assert_eq!(
        folder.tree(),
        installed,
        "the same setup again changes nothing"
    );
    // Another tester's setup over it writes its own name.
    folder
        .run(&test_build_for("Ann"), Action::Install)
        .expect("installed again");
    let notice = folder.read(tree::TEST_NOTICE).expect("the notice written");
    assert_eq!(
        test_build::recipient(&String::from_utf8_lossy(&notice)).as_deref(),
        Some("Ann")
    );
    folder.run(&first, Action::Uninstall).expect("uninstalled");
    assert_eq!(folder.tree(), before);
}

#[test]
fn the_licences_are_written_where_they_are_missing_or_older_and_no_record_names_them() {
    let folder = Folder::new("licences");
    folder.run(&v040(), Action::Install).expect("installed");
    let installed = folder.tree();
    assert_eq!(folder.read(tree::LICENCES).as_deref(), Some(LICENCES));
    let record = String::from_utf8(folder.read(record::FILE).expect("a record")).expect("text");
    assert!(!record.contains(tree::LICENCES), "{record}");

    folder.write(tree::LICENCES, b"an older list");
    folder.run(&v040(), Action::Install).expect("repaired");
    assert_eq!(folder.tree(), installed);
    std::fs::remove_file(folder.path(tree::LICENCES)).expect("removed");
    folder.run(&v040(), Action::Install).expect("repaired");
    assert_eq!(folder.tree(), installed);
}

#[test]
fn a_release_setup_over_a_test_build_takes_its_notice_away() {
    let folder = Folder::new("test-then-release");
    folder.run(&v040(), Action::Install).expect("installed");
    let release = folder.tree();
    folder
        .run(&test_build_for("Tester1"), Action::Install)
        .expect("installed");
    folder.run(&v040(), Action::Install).expect("installed");
    assert_eq!(folder.read(tree::TEST_NOTICE), None);
    assert_eq!(folder.record().wrote(Name::TestNotice), None);
    assert_eq!(folder.tree(), release);
}

#[test]
fn a_release_and_a_test_build_are_never_each_others_version_to_go_back_to() {
    for (installed, release) in [("0.4.0", "0.4.1"), ("0.4.1", "0.4.0"), ("0.4.1", "0.4.1")] {
        for release_first in [false, true] {
            let folder = Folder::new("kinds");
            let dev = |version| Payload {
                core: Bytes::new(b"MZ a test build's core").expect("hashed"),
                test_notice: test_build_for("Ann").test_notice,
                ..payload(version, DLL_040, Some(PROXY))
            };
            let plain = |version| payload(version, DLL_040, Some(PROXY));
            let (first, second) = if release_first {
                (plain(installed), dev(release))
            } else {
                (dev(installed), plain(release))
            };
            folder.run(&first, Action::Install).expect("installed");
            folder.write(in_version(installed, "retrofit.crash"), b"its own fault");
            folder
                .run(&second, Action::Install)
                .expect("installed over");
            let only = Slot {
                version: v(release),
                sha256: second.core.sha256.clone(),
            };
            assert_eq!(folder.slots(), Slots::installed(only));
            assert_eq!(
                folder.read(core_path(release)).as_deref(),
                Some(second.core.data)
            );
            assert_eq!(folder.read(in_version(release, "retrofit.crash")), None);
            let old = folder.path(tree::version_folder(v(installed)));
            assert_eq!(old.exists(), installed == release, "{installed}");
        }
    }
}

#[test]
fn a_test_build_whose_notice_was_deleted_is_still_one() {
    let folder = Folder::new("notice-deleted");
    folder
        .run(&test_build_for("Ann"), Action::Install)
        .expect("installed");
    std::fs::remove_file(folder.path(tree::TEST_NOTICE)).expect("deleted");
    folder
        .run(&payload("0.4.1", DLL_041, Some(PROXY)), Action::Install)
        .expect("installed over");
    assert_eq!(folder.slots(), Slots::installed(slot("0.4.1")));
}

#[test]
fn uninstall_after_install_leaves_the_folder_as_steam_left_it() {
    let folder = Folder::new("roundtrip");
    let before = folder.tree();
    folder.run(&v040(), Action::Install).expect("installed");
    // What the core and the loader write while the game runs, plus a settings change made through the in-game row.
    folder.write(tree::in_folder("retrofit.log"), b"log");
    folder.write(tree::in_folder("retrofit.prev.log"), b"older log");
    folder.write(tree::in_folder("retrofit.ini.tmp"), b"a cut write");
    folder.write(tree::in_folder("editor_play.png"), b"the Play icon");
    folder.write(tree::in_folder("tile_play.world"), b"the tile's world");
    // The game's cache of that world, written beside it.
    folder.write(
        tree::in_folder(r"Cache\Data\tile_play_6C5E69E273E63765.dco"),
        b"the game's cache",
    );
    folder.write(
        tree::in_folder(r"pictures\0b984e8aed388e7132fc41504d84da9f13972f97_280x160.png"),
        b"a Workshop item's picture",
    );
    folder.write(tree::in_folder(r"skin_rends\42_0_f.rend"), b"a skin's rend");
    folder.write(in_version("0.4.0", "confirmed"), b"");
    folder.write(in_version("0.4.0", "retrofit.starting"), b"1");
    folder.write(in_version("0.4.0", "retrofit.crash"), b"marker");
    folder.write(in_version("0.4.0", "retrofit.notice"), b"a notice up");
    folder.write(tree::SLOTS_TEMP, b"a cut write");
    let checked = Slots {
        checked: Some(1_763_661_600),
        ..folder.slots()
    };
    folder.write(tree::SLOTS, checked.to_text().as_bytes());
    folder.write(Name::Ini.relative(), PLAYERS_INI);
    folder.run(&v040(), Action::Uninstall).expect("uninstalled");
    assert_eq!(folder.tree(), before);
}

#[test]
fn an_update_runs_the_new_core_and_uninstall_removes_both_versions() {
    let folder = Folder::new("newer-core");
    let steam = folder.tree();
    folder.run(&v040(), Action::Install).expect("installed");
    let notes = folder
        .run(&payload("0.4.1", DLL_041, Some(PROXY)), Action::Install)
        .expect("updated");
    assert_eq!(
        folder.slots(),
        Slots {
            current: slot("0.4.1"),
            fresh: true,
            previous: Some(slot("0.4.0")),
            highest: v("0.4.1"),
            checked: None,
        }
    );
    assert_eq!(
        folder.read(core_path("0.4.0")).as_deref(),
        Some(core("0.4.0"))
    );
    assert_eq!(
        folder.read(core_path("0.4.1")).as_deref(),
        Some(core("0.4.1"))
    );
    assert!(
        notes.iter().any(|note| note.contains("goes back to 0.4.0")),
        "{notes:?}"
    );
    let record = folder.record();
    assert_eq!(
        record.wrote(Name::Core(v("0.4.1"))),
        Some(sha(core("0.4.1")).as_str())
    );
    assert_eq!(record.wrote(Name::Core(v("0.4.0"))), None);
    folder.write(in_version("0.4.0", "confirmed"), b"");
    folder.run(&v040(), Action::Uninstall).expect("uninstalled");
    assert_eq!(folder.tree(), steam);
}

#[test]
fn an_update_over_a_version_not_started_yet_replaces_it_and_keeps_the_one_that_ran() {
    let folder = Folder::new("over-staged");
    folder.run(&v040(), Action::Install).expect("installed");
    folder.stage("0.4.1");
    folder
        .run(&payload("0.4.2", DLL_041, Some(PROXY)), Action::Install)
        .expect("updated");
    let slots = folder.slots();
    assert_eq!(slots.current, slot("0.4.2"));
    assert_eq!(slots.previous, Some(slot("0.4.0")));
    assert!(slots.fresh);
    assert!(!folder.path(tree::version_folder(v("0.4.1"))).exists());
    assert!(folder.path(tree::version_folder(v("0.4.0"))).is_dir());
}

#[test]
fn an_update_over_a_version_that_never_got_to_the_menu_keeps_the_one_that_did() {
    let folder = Folder::new("over-stalled");
    folder.run(&v040(), Action::Install).expect("installed");
    folder.stage("0.4.1");
    folder.first_start();
    folder.write(in_version("0.4.1", "retrofit.starting"), b"2");
    folder
        .run(&payload("0.4.2", DLL_041, Some(PROXY)), Action::Install)
        .expect("updated");
    let slots = folder.slots();
    assert_eq!(slots.current, slot("0.4.2"));
    assert_eq!(slots.previous, Some(slot("0.4.0")));
    assert!(!folder.path(tree::version_folder(v("0.4.1"))).exists());
}

#[test]
fn the_same_setup_over_a_version_on_trial_begins_its_trial_again() {
    let folder = Folder::new("again-stalled");
    folder.run(&v040(), Action::Install).expect("installed");
    let v041 = payload("0.4.1", DLL_041, Some(PROXY));
    folder.run(&v041, Action::Install).expect("updated");
    folder.first_start();
    folder.write(in_version("0.4.1", "retrofit.starting"), b"2");
    folder.run(&v041, Action::Install).expect("run again");
    let slots = folder.slots();
    assert!(slots.fresh);
    assert_eq!(slots.previous, Some(slot("0.4.0")));
    assert_eq!(folder.read(in_version("0.4.1", "retrofit.starting")), None);

    folder.first_start();
    folder.run(&v041, Action::Install).expect("once more");
    assert!(!folder.slots().fresh, "its trial is over");
}

#[test]
fn an_older_setup_goes_back_and_updates_skip_what_it_went_back_from() {
    let folder = Folder::new("older");
    folder.run(&v040(), Action::Install).expect("installed");
    folder.stage("0.4.1");
    folder.first_start();
    let notes = folder.run(&v040(), Action::Install).expect("went back");
    assert_eq!(
        folder.slots(),
        Slots {
            current: slot("0.4.0"),
            fresh: false,
            previous: None,
            highest: v("0.4.1"),
            checked: None,
        }
    );
    assert!(!folder.path(tree::version_folder(v("0.4.1"))).exists());
    assert!(
        notes
            .iter()
            .any(|note| note.contains("skip the versions up to 0.4.1")),
        "{notes:?}"
    );
}

#[test]
fn a_version_tried_again_starts_without_what_it_left() {
    let folder = Folder::new("again-tried");
    folder.run(&v040(), Action::Install).expect("installed");
    // 0.4.1 started, then crashed in its own code, and the loader fell back to 0.4.0.
    folder.stage("0.4.1");
    folder.write(in_version("0.4.1", "confirmed"), b"");
    folder.write(in_version("0.4.1", "retrofit.starting"), b"3");
    folder.write(in_version("0.4.1", "retrofit.crash"), b"marker");
    folder.write(in_version("0.4.1", "retrofit.notice"), b"a notice up");
    folder.write(in_version("0.4.1", "retrofit.told"), b"0.5.0");
    let back = Slots {
        current: slot("0.4.0"),
        fresh: false,
        previous: None,
        highest: v("0.4.1"),
        checked: None,
    };
    folder.write(tree::SLOTS, back.to_text().as_bytes());
    let notes = folder
        .run(&payload("0.4.1", DLL_041, Some(PROXY)), Action::Install)
        .expect("tried again");
    assert_eq!(folder.read(in_version("0.4.1", "confirmed")), None);
    assert_eq!(folder.read(in_version("0.4.1", "retrofit.starting")), None);
    assert_eq!(folder.read(in_version("0.4.1", "retrofit.crash")), None);
    assert_eq!(folder.read(in_version("0.4.1", "retrofit.notice")), None);
    assert_eq!(folder.read(in_version("0.4.1", "retrofit.told")), None);
    assert!(folder.slots().fresh);
    assert!(
        notes.iter().any(|note| note.contains("tried again")),
        "{notes:?}"
    );
}

#[test]
fn what_this_setup_did_not_write_in_retrofits_folder_stays_and_is_named() {
    let folder = Folder::new("retrofit-others");
    folder.run(&v040(), Action::Install).expect("installed");
    folder.write(in_version("0.3.9", "retrofit_core.dll"), b"MZ an old core");
    folder.write(r"DLLModules\Retrofit\notes.txt", b"the player's");
    folder.write(in_version("0.4.0", "dump.dmp"), b"a crash dump");
    folder.write(
        tree::in_folder(r"Cache\Data\tile_play_6C5E69E273E63765.dco"),
        b"the game's cache",
    );
    folder.write(tree::in_folder(r"Cache\Data\other.dco"), b"not ours");
    let picture = tree::in_folder(r"pictures\0b984e8aed388e7132fc41504d84da9f13972f97_280x160.png");
    folder.write(&picture, b"a Workshop item's picture");
    folder.write(tree::in_folder(r"pictures\mine.png"), b"the player's");
    let rend = tree::in_folder(r"skin_rends\42_0_f.rend");
    folder.write(&rend, b"a skin's rend");
    let icon = tree::in_folder(r"skin_rends\42_0.png");
    folder.write(&icon, b"a skin's icon");
    folder.write(tree::in_folder(r"skin_rends\mine.rend"), b"the player's");
    let listed = plan(&folder.survey(), &v040(), Action::Uninstall)
        .expect("a plan")
        .changes();
    let kept = format!(
        "delete what Retrofit keeps in {}",
        tree::skin_rends_folder()
    );
    assert_eq!(listed.iter().filter(|change| **change == kept).count(), 1);
    let notes = folder.run(&v040(), Action::Uninstall).expect("uninstalled");
    assert!(
        folder
            .path(tree::in_folder(r"Cache\Data\other.dco"))
            .is_file()
    );
    assert!(
        !folder
            .path(tree::in_folder(
                r"Cache\Data\tile_play_6C5E69E273E63765.dco"
            ))
            .exists()
    );
    assert!(
        folder
            .path(in_version("0.3.9", "retrofit_core.dll"))
            .is_file()
    );
    assert!(folder.path(r"DLLModules\Retrofit\notes.txt").is_file());
    assert!(!folder.path(&picture).exists());
    assert!(!folder.path(&rend).exists());
    assert!(!folder.path(&icon).exists());
    assert!(folder.path(tree::in_folder(r"pictures\mine.png")).is_file());
    assert!(folder.path(in_version("0.4.0", "dump.dmp")).is_file());
    assert_eq!(folder.read(core_path("0.4.0")), None);
    assert_eq!(folder.read(tree::SLOTS), None);
    assert!(
        notes.iter().any(|note| note.contains("0.3.9")
            && note.contains("notes.txt")
            && note.contains(r"0.4.0\dump.dmp")
            && note.contains(r"Cache\Data\other.dco")
            && note.contains(r"pictures\mine.png")
            && note.contains(r"skin_rends\mine.rend")
            && !note.contains("tile_play_")),
        "{notes:?}"
    );
}

#[test]
fn a_damaged_slots_file_is_written_again_by_install() {
    let folder = Folder::new("slots-damaged");
    folder.run(&v040(), Action::Install).expect("installed");
    folder.write(tree::SLOTS, b"format 9\n");
    let notes = folder.run(&v040(), Action::Install).expect("repaired");
    assert_eq!(folder.slots(), Slots::installed(slot("0.4.0")));
    assert!(
        notes.iter().any(|note| note.contains("could not be read")),
        "{notes:?}"
    );
}

#[test]
fn a_core_changed_by_hand_is_left_alone_unless_taken_over() {
    let folder = Folder::new("hand-core");
    folder.run(&v040(), Action::Install).expect("installed");
    folder.write(core_path("0.4.0"), HAND_CORE);
    let before = folder.tree();
    assert_eq!(
        folder.run(&v040(), Action::Install),
        Err(Refusal::NotWrittenBySetup)
    );
    assert_eq!(folder.tree(), before);
    folder.run(&v040(), Action::TakeOver).expect("taken over");
    assert_eq!(
        folder.read(core_path("0.4.0")).as_deref(),
        Some(core("0.4.0"))
    );
}

#[test]
fn a_version_folder_that_is_a_junction_is_refused() {
    let folder = Folder::new("version-junction");
    folder.run(&v040(), Action::Install).expect("installed");
    let elsewhere = folder.top.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).expect("the junction's target");
    junction(&folder.path(tree::version_folder(v("0.4.1"))), &elsewhere);
    assert!(Survey::with(&folder.release, identify).is_err());
}

#[test]
fn installing_again_changes_nothing_but_keeps_the_record() {
    let folder = Folder::new("again");
    folder.run(&v040(), Action::Install).expect("installed");
    folder.write(Name::Ini.relative(), PLAYERS_INI);
    let first = folder.tree();
    let notes = folder
        .run(&v040(), Action::Install)
        .expect("installed again");
    assert_eq!(folder.tree(), first);
    assert!(
        notes
            .iter()
            .any(|note| note.contains("retrofit.ini is kept")),
        "{notes:?}"
    );
}

#[test]
fn an_update_replaces_the_dll_and_keeps_the_settings() {
    let folder = Folder::new("update");
    folder.run(&v040(), Action::Install).expect("installed");
    folder.write(Name::Ini.relative(), PLAYERS_INI);
    folder
        .run(
            &payload("0.4.1", DLL_041, Some(NEWER_PROXY)),
            Action::Install,
        )
        .expect("updated");
    assert_eq!(folder.read(Name::Dll.relative()).as_deref(), Some(DLL_041));
    assert_eq!(
        folder.read(Name::Slot.relative()).as_deref(),
        Some(NEWER_PROXY)
    );
    assert_eq!(
        folder.read(Name::Original.relative()).as_deref(),
        Some(RUNTIME)
    );
    assert_eq!(
        folder.read(Name::Ini.relative()).as_deref(),
        Some(PLAYERS_INI)
    );
    let record = folder.record();
    assert_eq!(record.version, v("0.4.1"));
    assert!(record.made_modules() && record.moved_original());
}

#[test]
fn the_same_version_keeps_the_crash_marker_and_says_what_it_means() {
    let folder = Folder::new("marker");
    folder.run(&v040(), Action::Install).expect("installed");
    let marker = in_version("0.4.0", "retrofit.crash");
    folder.write(&marker, b"marker");
    let notes = folder.run(&v040(), Action::Install).expect("repaired");
    assert_eq!(folder.read(&marker).as_deref(), Some(&b"marker"[..]));
    assert!(
        notes.iter().any(|note| note.contains("stays off")),
        "{notes:?}"
    );
}

#[test]
fn a_loader_that_was_there_before_is_never_touched() {
    let folder = Folder::new("foreign-injector");
    std::fs::rename(
        folder.path(Name::Slot.relative()),
        folder.path(Name::Original.relative()),
    )
    .expect("moved");
    folder.write(Name::Slot.relative(), FOREIGN_PROXY);
    folder.write(r"DLLModules\OtherMod.dll", b"MZ other");
    let before = folder.tree();
    let notes = folder.run(&v040(), Action::Install).expect("installed");
    assert_eq!(
        folder.read(Name::Slot.relative()).as_deref(),
        Some(FOREIGN_PROXY)
    );
    assert!(
        notes.iter().any(|note| note.contains("was here already")),
        "{notes:?}"
    );
    let record = folder.record();
    assert!(
        !record.made_modules() && !record.moved_original() && record.wrote(Name::Slot).is_none()
    );
    folder.run(&v040(), Action::Uninstall).expect("uninstalled");
    assert_eq!(folder.tree(), before);
}

#[test]
fn another_loader_in_the_slot_gets_retrofit_beside_it_and_a_note() {
    let folder = Folder::new("other-loader");
    folder.write(Name::Slot.relative(), b"SMModLoader proxy");
    folder.write("vcruntime140_1_orig.dll", RUNTIME);
    let notes = folder
        .run(&v040(), Action::Install)
        .expect("installed beside it");
    assert_eq!(
        folder.read(Name::Slot.relative()).as_deref(),
        Some(&b"SMModLoader proxy"[..])
    );
    assert_eq!(folder.read(Name::Original.relative()), None);
    assert_eq!(folder.read(Name::Dll.relative()).as_deref(), Some(DLL_040));
    assert!(
        notes.iter().any(|note| note.contains("Another loader")),
        "{notes:?}"
    );
}

#[test]
fn a_copy_installed_by_hand_is_left_alone_unless_taken_over() {
    let folder = Folder::new("by-hand");
    std::fs::rename(
        folder.path(Name::Slot.relative()),
        folder.path(Name::Original.relative()),
    )
    .expect("moved");
    folder.write(Name::Slot.relative(), FOREIGN_PROXY);
    folder.write(Name::Dll.relative(), HAND_DLL);
    folder.write(Name::Ini.relative(), PLAYERS_INI);
    let before = folder.tree();
    assert_eq!(
        folder.run(&v040(), Action::Install),
        Err(Refusal::NotWrittenBySetup)
    );
    assert_eq!(folder.tree(), before);
    assert_eq!(
        folder.run(&v040(), Action::Uninstall),
        Err(Refusal::NothingRecorded(None))
    );
    assert_eq!(folder.tree(), before);

    folder.run(&v040(), Action::TakeOver).expect("taken over");
    assert_eq!(folder.read(Name::Dll.relative()).as_deref(), Some(DLL_040));
    assert_eq!(
        folder.read(Name::Ini.relative()).as_deref(),
        Some(PLAYERS_INI)
    );
    assert_eq!(folder.record().wrote(Name::Ini), None);
}

#[test]
fn the_same_bytes_put_there_by_hand_are_adopted_without_asking() {
    let folder = Folder::new("same-bytes");
    folder.write(Name::Dll.relative(), DLL_040);
    folder.run(&v040(), Action::Install).expect("installed");
    assert!(folder.record().wrote(Name::Dll).is_some());
}

#[test]
fn a_dll_replaced_after_install_is_kept_with_its_settings_and_the_injector() {
    let folder = Folder::new("replaced");
    folder.run(&v040(), Action::Install).expect("installed");
    folder.write(Name::Dll.relative(), HAND_DLL);
    folder.write(tree::in_folder("retrofit.log"), b"log");
    assert_eq!(
        folder.run(&v040(), Action::Install),
        Err(Refusal::NotWrittenBySetup)
    );
    let notes = folder.run(&v040(), Action::Uninstall).expect("uninstalled");
    assert_eq!(folder.read(Name::Dll.relative()).as_deref(), Some(HAND_DLL));
    assert_eq!(folder.read(Name::Ini.relative()).as_deref(), Some(INI));
    assert_eq!(
        folder.read(tree::in_folder("retrofit.log")).as_deref(),
        Some(&b"log"[..])
    );
    assert_eq!(folder.read(Name::Slot.relative()).as_deref(), Some(PROXY));
    assert_eq!(folder.read(record::FILE), None);
    assert!(
        notes
            .iter()
            .any(|note| note.contains("retrofit.dll was replaced")),
        "{notes:?}"
    );
    assert!(
        notes.iter().any(|note| note.contains("retrofit.dll.")),
        "{notes:?}"
    );
}

#[test]
fn the_injector_stays_while_another_mod_uses_it() {
    let folder = Folder::new("users");
    folder.run(&v040(), Action::Install).expect("installed");
    folder.write(r"DLLModules\OtherMod.dll", b"MZ other");
    let notes = folder.run(&v040(), Action::Uninstall).expect("uninstalled");
    assert_eq!(folder.read(Name::Slot.relative()).as_deref(), Some(PROXY));
    assert_eq!(
        folder.read(Name::Original.relative()).as_deref(),
        Some(RUNTIME)
    );
    assert!(folder.path("DLLModules").is_dir());
    assert_eq!(folder.read(Name::Dll.relative()), None);
    assert!(
        notes.iter().any(|note| note.contains("OtherMod.dll")),
        "{notes:?}"
    );
}

#[test]
fn after_a_steam_verify_the_newer_runtime_is_the_one_kept() {
    let folder = Folder::new("verify");
    folder.run(&v040(), Action::Install).expect("installed");
    // A verify (or a game update) puts the game's runtime back into the slot and leaves the old copy as
    // `vcruntime140_1_.dll`.
    folder.write(Name::Slot.relative(), NEWER_RUNTIME);
    folder.run(&v040(), Action::Install).expect("repaired");
    assert_eq!(folder.read(Name::Slot.relative()).as_deref(), Some(PROXY));
    assert_eq!(
        folder.read(Name::Original.relative()).as_deref(),
        Some(NEWER_RUNTIME)
    );
    folder.run(&v040(), Action::Uninstall).expect("uninstalled");
    assert_eq!(
        folder.read(Name::Slot.relative()).as_deref(),
        Some(NEWER_RUNTIME)
    );
    assert_eq!(folder.read(Name::Original.relative()), None);
}

#[test]
fn an_uninstall_after_a_steam_verify_takes_the_runtimes_copy_with_it() {
    let folder = Folder::new("verify-uninstall");
    let before = folder.tree();
    folder.run(&v040(), Action::Install).expect("installed");
    folder.write(Name::Slot.relative(), RUNTIME);
    let notes = folder.run(&v040(), Action::Uninstall).expect("uninstalled");
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(folder.tree(), before);
}

#[test]
fn a_version_retrofit_gave_way_from_goes_with_the_uninstall() {
    let folder = Folder::new("gave-way");
    let before = folder.tree();
    folder.run(&v040(), Action::Install).expect("installed");
    let slots = folder.slots();
    folder.stage("0.4.1");
    folder.write(in_version("0.4.1", "retrofit.crash"), b"a fault");
    // The loader fell back to 0.4.0, which leaves 0.4.1 in slots.txt only as `highest`.
    let back = Slots {
        highest: v("0.4.1"),
        ..slots
    };
    folder.write(tree::SLOTS, back.to_text().as_bytes());
    let notes = folder.run(&v040(), Action::Uninstall).expect("uninstalled");
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(folder.tree(), before);
}

#[test]
fn a_damaged_version_retrofit_gave_way_from_is_written_over_by_its_setup() {
    let folder = Folder::new("gave-way-damaged");
    folder.run(&v040(), Action::Install).expect("installed");
    let slots = folder.slots();
    folder.stage("0.4.1");
    folder.write(in_version("0.4.1", "retrofit_core.dll"), b"MZ cut sho");
    folder.write(in_version("0.4.1", "retrofit.crash"), b"does not match");
    let back = Slots {
        highest: v("0.4.1"),
        ..slots
    };
    folder.write(tree::SLOTS, back.to_text().as_bytes());
    folder
        .run(&payload("0.4.1", DLL_041, Some(PROXY)), Action::Install)
        .expect("installed over it");
    assert_eq!(folder.slots().current.version, v("0.4.1"));
    assert_eq!(folder.read(in_version("0.4.1", "retrofit.crash")), None);
    folder.run(&v040(), Action::Uninstall).expect("uninstalled");
    assert_eq!(folder.read(in_version("0.4.1", "retrofit_core.dll")), None);
}

#[test]
fn a_damaged_version_this_setup_wrote_is_written_over_and_uninstalled_once_given_way_from() {
    for action in [Action::Install, Action::Uninstall] {
        let folder = Folder::new("gave-way-recorded");
        let before = folder.tree();
        let newer = payload("0.4.1", DLL_041, Some(PROXY));
        folder.run(&v040(), Action::Install).expect("installed");
        let slots = folder.slots();
        folder.run(&newer, Action::Install).expect("updated");
        folder.write(core_path("0.4.1"), b"MZ cut sho");
        folder.write(in_version("0.4.1", "retrofit.crash"), b"does not match");
        let back = Slots {
            highest: v("0.4.1"),
            ..slots
        };
        folder.write(tree::SLOTS, back.to_text().as_bytes());
        let notes = folder.run(&newer, action).expect("not refused");
        if action == Action::Install {
            assert_eq!(folder.slots().current, slot("0.4.1"));
            assert_eq!(
                folder.read(core_path("0.4.1")).as_deref(),
                Some(core("0.4.1"))
            );
        } else {
            assert!(notes.is_empty(), "{notes:?}");
            assert_eq!(folder.tree(), before);
        }
    }
}

#[test]
fn a_broken_loader_is_refused_before_anything_is_written() {
    // How each folder is broken, and the refusal the setup gives.
    type Break = fn(&Folder);
    let cases: [(&str, Break, Refusal); 3] = [
        (
            "injector-alone",
            |folder| folder.write(Name::Slot.relative(), PROXY),
            Refusal::InjectorWithoutRuntime,
        ),
        (
            "slot-missing",
            |folder| std::fs::remove_file(folder.path(Name::Slot.relative())).expect("removed"),
            Refusal::NoRuntime,
        ),
        (
            "strange-original",
            |folder| folder.write(Name::Original.relative(), b"not a runtime"),
            Refusal::StrangeOriginal,
        ),
    ];
    for (name, break_it, refusal) in cases {
        let folder = Folder::new(name);
        break_it(&folder);
        let before = folder.tree();
        assert_eq!(folder.run(&v040(), Action::Install), Err(refusal), "{name}");
        assert_eq!(folder.tree(), before, "{name}");
    }
}

#[test]
fn a_setup_without_its_payload_or_its_injector_says_so() {
    let folder = Folder::new("payloads");
    assert_eq!(
        folder.run(&payload("0.4.0", b"", Some(PROXY)), Action::Install),
        Err(Refusal::NoPayload)
    );
    assert_eq!(
        folder.run(&payload("0.4.0", DLL_040, None), Action::Install),
        Err(Refusal::NoInjector)
    );
}

#[test]
fn a_damaged_record_blocks_uninstall_and_install_repairs_it() {
    let folder = Folder::new("damaged");
    folder.run(&v040(), Action::Install).expect("installed");
    folder.write(
        record::FILE,
        b"format 3\nversion 0.4.0\nstate complete\nwrote 00 C:\\Windows\\x.dll\n",
    );
    let before = folder.tree();
    match folder.run(&v040(), Action::Uninstall) {
        Err(Refusal::NothingRecorded(Some(why))) => assert!(why.contains("line 4"), "{why}"),
        other => panic!("not refused: {other:?}"),
    }
    assert_eq!(folder.tree(), before);
    // The DLL and the proxy match the payload byte for byte, so install adopts both and writes a complete record again.
    folder.run(&v040(), Action::Install).expect("repaired");
    let record = folder.record();
    assert!(
        record.complete && record.wrote(Name::Dll).is_some() && record.wrote(Name::Slot).is_some()
    );
    folder.run(&v040(), Action::Uninstall).expect("uninstalled");
    assert_eq!(folder.read(Name::Slot.relative()).as_deref(), Some(RUNTIME));
}

#[test]
fn an_install_cut_short_is_finished_by_installing_again() {
    let folder = Folder::new("cut");
    let full = plan(&folder.survey(), &v040(), Action::Install).expect("a plan");
    // Run the plan up to its first change: DLLModules, Retrofit's folder and the record marked `installing`.
    let cut = Plan {
        steps: full.steps[..3].to_vec(),
        notes: Vec::new(),
    };
    apply(&folder.release, &cut, |_| {}).expect("applied in part");
    assert!(!folder.record().complete);
    folder.run(&v040(), Action::Install).expect("finished");
    let record = folder.record();
    assert!(record.complete && record.made_modules() && record.moved_original());
    assert_eq!(folder.read(Name::Slot.relative()).as_deref(), Some(PROXY));
}

#[test]
fn a_failed_step_puts_back_every_step_before_it() {
    let folder = Folder::new("rollback");
    // retrofit.ini as a folder: the survey sees no settings file, and writing one over the folder fails.
    std::fs::create_dir_all(folder.path(Name::Ini.relative()))
        .expect("a folder in the ini's place");
    let before = folder.tree();
    let plan = plan(&folder.survey(), &v040(), Action::Install).expect("a plan");
    let failure = apply(&folder.release, &plan, |_| {}).expect_err("the ini cannot be written");
    assert!(failure.step.contains("retrofit.ini"), "{failure}");
    assert!(failure.not_rolled_back.is_empty(), "{failure}");
    assert_eq!(folder.tree(), before);
}

#[test]
fn progress_counts_the_changes_the_page_listed_and_nothing_else() {
    let folder = Folder::new("progress");
    let plan = plan(&folder.survey(), &v040(), Action::Install).expect("a plan");
    let mut seen = Vec::new();
    apply(&folder.release, &plan, |progress| seen.push(progress)).expect("applied");
    let listed = plan.changes();
    assert!(!listed.is_empty());
    let expected: Vec<Progress> = listed
        .iter()
        .enumerate()
        .map(|(done, what)| Progress::Change {
            done,
            what: what.clone(),
        })
        .collect();
    assert_eq!(seen, expected);
}

#[test]
fn a_plan_that_only_writes_the_record_reports_no_change() {
    let folder = Folder::new("progress-none");
    folder.run(&v040(), Action::Install).expect("installed");
    let plan = plan(&folder.survey(), &v040(), Action::Install).expect("a plan");
    assert!(plan.changes().is_empty(), "{:?}", plan.changes());
    let mut seen = Vec::new();
    apply(&folder.release, &plan, |progress| seen.push(progress)).expect("applied");
    assert!(seen.is_empty(), "{seen:?}");
}

#[test]
fn a_failed_step_is_announced_then_reported_before_the_rollback() {
    let folder = Folder::new("progress-rollback");
    std::fs::create_dir_all(folder.path(Name::Ini.relative()))
        .expect("a folder in the ini's place");
    let plan = plan(&folder.survey(), &v040(), Action::Install).expect("a plan");
    let mut seen = Vec::new();
    let failure = apply(&folder.release, &plan, |progress| seen.push(progress))
        .expect_err("the ini cannot be written");
    let Some((Progress::RollingBack { step }, before)) = seen.split_last() else {
        panic!("no rollback reported: {seen:?}");
    };
    assert_eq!(step, &failure.step);
    assert_eq!(
        before.last(),
        Some(&Progress::Change {
            done: before.len() - 1,
            what: failure.step.clone(),
        })
    );
}

#[test]
fn an_uninstall_stopped_after_the_runtime_went_back_puts_everything_back() {
    let folder = Folder::new("uninstall-rollback");
    folder.run(&v040(), Action::Install).expect("installed");
    folder.write(tree::in_folder("retrofit.log"), b"log");
    // A folder occupying the record's set-aside name: leftovers are cleared only as files, so that step fails after
    // the runtime is back in the slot.
    std::fs::create_dir_all(folder.path(format!("{}.retrofit-old", record::FILE)))
        .expect("a folder in the way");
    let before = folder.tree();
    let plan = plan(&folder.survey(), &v040(), Action::Uninstall).expect("a plan");
    let failure =
        apply(&folder.release, &plan, |_| {}).expect_err("the record cannot be set aside");
    assert!(
        failure.step.starts_with("delete the setup's record"),
        "{failure}"
    );
    assert!(failure.not_rolled_back.is_empty(), "{failure}");
    assert_eq!(folder.tree(), before);
    assert_eq!(folder.read(Name::Slot.relative()).as_deref(), Some(PROXY));
}

// Opens `path` the way another program would hold it: others may read it but not write, rename or replace it.
fn held(path: &Path) -> File {
    const FILE_SHARE_READ: u32 = 1;
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .expect("held open")
}

#[test]
fn a_rollback_that_cannot_refill_the_slot_keeps_the_runtimes_copy() {
    let folder = Folder::new("rollback-install-held");
    std::fs::create_dir_all(folder.path(Name::Ini.relative()))
        .expect("a folder in the ini's place");
    let plan = plan(&folder.survey(), &v040(), Action::Install).expect("a plan");
    let mut slot = None;
    let failure = apply(&folder.release, &plan, |progress| {
        if matches!(progress, Progress::RollingBack { .. }) {
            slot = Some(held(&folder.path(Name::Slot.relative())));
        }
    })
    .expect_err("the ini cannot be written");
    drop(slot);
    assert_eq!(failure.not_rolled_back.len(), 2, "{failure}");
    assert_eq!(folder.read(Name::Slot.relative()).as_deref(), Some(PROXY));
    assert_eq!(
        folder.read(Name::Original.relative()).as_deref(),
        Some(RUNTIME)
    );
}

#[test]
fn an_uninstalls_rollback_that_cannot_write_the_slot_leaves_the_runtime_in_it() {
    let folder = Folder::new("rollback-uninstall-held");
    folder.run(&v040(), Action::Install).expect("installed");
    std::fs::create_dir_all(folder.path(format!("{}.retrofit-old", record::FILE)))
        .expect("a folder in the way");
    let plan = plan(&folder.survey(), &v040(), Action::Uninstall).expect("a plan");
    let mut slot = None;
    let failure = apply(&folder.release, &plan, |progress| {
        if matches!(progress, Progress::RollingBack { .. }) {
            slot = Some(held(&folder.path(Name::Slot.relative())));
        }
    })
    .expect_err("the record cannot be set aside");
    drop(slot);
    assert_eq!(failure.not_rolled_back.len(), 1, "{failure}");
    for name in [Name::Slot, Name::Original] {
        assert_eq!(folder.read(name.relative()).as_deref(), Some(RUNTIME));
    }
}

// A junction made with cmd's mklink, which needs no administrator rights.
fn junction(link: &Path, target: &Path) {
    let status = Command::new("cmd")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .stdout(Stdio::null())
        .status()
        .expect("cmd ran");
    assert!(status.success(), "no junction at {}", link.display());
}

#[test]
fn a_dllmodules_junction_is_refused_and_nothing_lands_where_it_points() {
    let folder = Folder::new("junction");
    let modules = folder.path(Name::Modules.relative());
    let elsewhere = folder.top.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).expect("the junction's target");
    std::fs::create_dir_all(&modules).expect("DLLModules");
    // A plan made while DLLModules was a plain folder, run after it became a junction.
    let plan = plan(&folder.survey(), &v040(), Action::Install).expect("a plan");
    std::fs::remove_dir(&modules).expect("the plain folder removed");
    junction(&modules, &elsewhere);
    assert!(Survey::with(&folder.release, identify).is_err());
    let failure = apply(&folder.release, &plan, |_| {}).expect_err("refused");
    assert!(failure.step.contains("hold"), "{failure}");
    assert_eq!(std::fs::read_dir(&elsewhere).expect("listed").count(), 0);
    assert_eq!(folder.read(Name::Slot.relative()).as_deref(), Some(RUNTIME));
    assert_eq!(folder.read(Name::Original.relative()), None);
}

#[test]
fn a_hard_link_under_a_setup_name_is_never_read_or_written_through() {
    for (at, name) in [(record::FILE, "record"), (&*Name::Dll.relative(), "dll")] {
        let folder = Folder::new(&format!("hardlink-{name}"));
        std::fs::create_dir_all(folder.path(tree::FOLDER))
            .expect("DLLModules and Retrofit's folder");
        let plan = plan(&folder.survey(), &v040(), Action::Install).expect("a plan");
        // A file outside the game folder, linked in under one of the setup's names after the plan was made.
        let outside = folder.top.join("outside.txt");
        std::fs::write(&outside, b"not the setup's to read").expect("the linked file");
        std::fs::hard_link(&outside, folder.path(at)).expect("a hard link");
        let before = folder.tree();
        assert!(Survey::with(&folder.release, identify).is_err(), "{at}");
        let failure = apply(&folder.release, &plan, |_| {}).expect_err("refused");
        assert!(failure.error.to_string().contains("is a link"), "{failure}");
        assert!(failure.not_rolled_back.is_empty(), "{failure}");
        // Every step before the refused one was undone, and the linked file still holds what it held.
        assert_eq!(folder.tree(), before, "{at}");
        assert_eq!(
            std::fs::read(&outside).expect("read"),
            b"not the setup's to read"
        );
    }
}

#[test]
fn an_install_stopped_at_any_step_keeps_a_runtime_in_the_slot_and_installing_again_finishes() {
    let reference = Folder::new("stop-reference");
    let steps = plan(&reference.survey(), &v040(), Action::Install)
        .expect("a plan")
        .steps
        .len();
    reference.run(&v040(), Action::Install).expect("installed");
    let mut installed = reference.tree();
    installed.remove(record::FILE);
    let recorded = reference.record();
    for stop in 0..=steps {
        let folder = Folder::new(&format!("stop-{stop}"));
        let full = plan(&folder.survey(), &v040(), Action::Install).expect("a plan");
        let part = Plan {
            steps: full.steps[..stop].to_vec(),
            notes: Vec::new(),
        };
        apply(&folder.release, &part, |_| {}).expect("applied in part");
        match folder.read(Name::Slot.relative()).as_deref() {
            Some(RUNTIME) => {}
            Some(PROXY) => assert_eq!(
                folder.read(Name::Original.relative()).as_deref(),
                Some(RUNTIME),
                "stop {stop}"
            ),
            other => panic!("stop {stop}: the slot holds {other:?}"),
        }
        folder.run(&v040(), Action::Install).expect("finished");
        let mut tree = folder.tree();
        tree.remove(record::FILE);
        assert_eq!(tree, installed, "stop {stop}");
        let record = folder.record();
        assert!(record.complete, "stop {stop}");
        for name in [Name::Slot, Name::Dll, Name::Ini] {
            assert_eq!(record.wrote(name), recorded.wrote(name), "stop {stop}");
        }
    }
}

#[test]
fn an_update_cut_after_its_first_record_write_is_still_this_setups_copy() {
    let v041 = payload("0.4.1", DLL_041, Some(PROXY));
    for (name, finish) in [
        ("install", Action::Install),
        ("uninstall", Action::Uninstall),
    ] {
        let folder = Folder::new(&format!("cut-update-{name}"));
        let steam = folder.tree();
        folder.run(&v040(), Action::Install).expect("installed");
        let update = plan(&folder.survey(), &v041, Action::Install).expect("an update");
        let cut = Plan {
            steps: update.steps[..1].to_vec(),
            notes: Vec::new(),
        };
        apply(&folder.release, &cut, |_| {}).expect("the record written");
        let record = folder.record();
        assert!(!record.complete && record.version == v("0.4.1"));
        assert_eq!(folder.read(Name::Dll.relative()).as_deref(), Some(DLL_040));
        folder
            .run(&v041, finish)
            .unwrap_or_else(|refusal| panic!("{name} refused: {refusal}"));
        if finish == Action::Install {
            assert_eq!(folder.read(Name::Dll.relative()).as_deref(), Some(DLL_041));
            assert!(folder.record().complete);
            let text = folder.read(record::FILE).expect("the record");
            assert!(
                !String::from_utf8_lossy(&text).contains("\nwas "),
                "a complete record keeps no was lines"
            );
        } else {
            assert_eq!(folder.tree(), steam);
        }
    }
}

#[test]
fn files_a_cut_run_left_beside_the_setups_names_are_cleared_and_no_others() {
    let folder = Folder::new("leftovers");
    let leftovers = [
        "vcruntime140_1.dll.retrofit-new",
        r"DLLModules\retrofit.dll.retrofit-old",
        r"DLLModules\Retrofit\retrofit-install.txt.retrofit-new",
        r"DLLModules\Retrofit\0.4.0\retrofit_core.dll.retrofit-new",
        r"DLLModules\Retrofit\slots.txt.retrofit-old",
    ];
    for leftover in leftovers {
        folder.write(leftover, b"left by a run cut short");
    }
    folder.write(r"DLLModules\other.dll.retrofit-new", b"another program's");
    // Writing beside the slot needs its .retrofit-new name free, so a successful install shows the cleanup ran first.
    folder.run(&v040(), Action::Install).expect("installed");
    for leftover in leftovers {
        assert_eq!(folder.read(leftover), None, "{leftover}");
    }
    assert_eq!(
        folder.read(r"DLLModules\other.dll.retrofit-new").as_deref(),
        Some(&b"another program's"[..])
    );
}

#[test]
fn a_vsrcore_install_is_replaced_and_its_settings_become_retrofits() {
    let folder = Folder::new("vsrcore");
    let steam = folder.tree();
    folder.to_vsrcore();
    folder.write(r"DLLModules\other.dll", b"another mod");
    let survey = folder.survey();
    assert_eq!(survey.vsrcore.files.len(), 7, "{survey:?}");
    assert!(!survey.ini);

    let notes = folder.run(&v040(), Action::Install).expect("installed");

    assert_eq!(
        folder.beside_loader(),
        ["Retrofit", "other.dll", "retrofit.dll"]
    );
    assert_eq!(folder.read(tree::INI).as_deref(), Some(PLAYERS_INI));
    assert_eq!(
        folder.record().wrote(Name::Ini),
        Some(sha(PLAYERS_INI).as_str())
    );
    assert!(
        notes.iter().any(
            |note| note.starts_with("VSRCore, Retrofit's former name, is removed")
                && note.ends_with("Its settings become Retrofit's.")
        ),
        "{notes:?}"
    );
    assert!(
        !folder
            .tree()
            .keys()
            .any(|path| path.to_lowercase().contains("vsrcore") || path.ends_with(".retrofit-old")),
        "{:?}",
        folder.tree().keys()
    );

    // The carried-over settings are the setup's to remove, as the default ones would be.
    std::fs::remove_file(folder.path(r"DLLModules\other.dll")).expect("the other mod gone");
    folder.run(&v040(), Action::Uninstall).expect("uninstalled");
    // DLLModules was created by VSRCore's setup, so it stays.
    let mut expected = steam;
    expected.insert(r"DLLModules\".to_owned(), Vec::new());
    assert_eq!(folder.tree(), expected);
}

#[test]
fn retrofits_own_settings_outrank_vsrcores() {
    let folder = Folder::new("vsrcore-both");
    folder.run(&v040(), Action::Install).expect("installed");
    folder.to_vsrcore();
    let notes = folder.run(&v040(), Action::Install).expect("repaired");
    assert_eq!(folder.read(tree::INI).as_deref(), Some(INI));
    assert_eq!(folder.beside_loader(), ["Retrofit", "retrofit.dll"]);
    assert!(
        notes
            .iter()
            .any(|note| note.ends_with("Retrofit's own settings stay; VSRCore's go with it.")),
        "{notes:?}"
    );
}

#[test]
fn a_failed_step_puts_vsrcore_back_as_it_was() {
    let folder = Folder::new("vsrcore-rollback");
    folder.to_vsrcore();
    // The last of VSRCore's files to go: by then every other one is set aside and its settings are Retrofit's.
    let _log = held(&folder.path(r"DLLModules\vsrcore.log"));
    let before = folder.tree();
    let plan = plan(&folder.survey(), &v040(), Action::Install).expect("a plan");
    assert!(
        plan.changes()
            .iter()
            .any(|change| change == r"delete DLLModules\vsrcore.dll"),
        "{:?}",
        plan.changes()
    );
    let failure = apply(&folder.release, &plan, |_| {}).expect_err("the log cannot be deleted");
    assert_eq!(failure.step, r"delete DLLModules\vsrcore.log");
    assert!(failure.not_rolled_back.is_empty(), "{failure}");
    assert_eq!(folder.tree(), before);
}
