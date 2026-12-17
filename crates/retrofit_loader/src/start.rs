//! The loader's work at game start: pick the version slots.txt names, or its fallback, verify it by SHA-256, load it by
//! full path and start it with its folders and notes on what the loader decided.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{mem, ptr};

use retrofit_update::abi::{START_SYMBOL, StartBuffers, StartFn};
use retrofit_update::core_file::CoreFile;
use retrofit_update::disk;
use retrofit_update::layout;
use retrofit_update::log_time;
use retrofit_update::slots::{self, Found, GaveWay, Slot, Slots, Start};
use retrofit_update::start_note::{self, Arrival};
use retrofit_update::test_build::IS_TEST_BUILD;
use retrofit_update::trial;
use retrofit_update::version::Version;
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn run(loader: HMODULE) {
    // SM-DLL-Injector also loads into the game's other tools in Release\; Retrofit does nothing there.
    let Some(exe) = layout::module_file(ptr::null_mut()) else {
        return;
    };
    if !layout::is_game_exe(&exe) {
        return;
    }
    let Some(modules_dir) =
        layout::module_file(loader).and_then(|path| path.parent().map(Path::to_path_buf))
    else {
        return;
    };
    if let Err(reason) = start(&modules_dir) {
        write_off_log(&modules_dir, &reason);
    }
}

// Starts the core, or returns why it could not.
fn start(modules_dir: &Path) -> Result<(), String> {
    let begun = Instant::now();
    let Chosen {
        core,
        version_dir,
        mut notes,
    } = choose(modules_dir, !IS_TEST_BUILD, load_core)?;
    notes.push(time_note(begun.elapsed()));
    let buffers = StartBuffers::new(modules_dir, &version_dir, &notes);
    // SAFETY: `core` is the core's retrofit_start with abi.rs's StartFn signature, and the arguments point into
    // `buffers`, which outlives the call.
    unsafe { core(&buffers.args()) };
    Ok(())
}

// Why a core was not loaded.
#[derive(Debug)]
struct Refusal {
    why: String,
    // The file was locked or memory was short, so the next start may well load it.
    passing: bool,
}

// The version that runs, its loaded core, and the log notes about the choice.
struct Chosen<T> {
    core: T,
    version_dir: PathBuf,
    notes: Vec<String>,
}

// With `falls_back`, a new version that `load` refuses is rolled back to its fallback. Only releases do this; a test
// build stays off so that its tester reports the refusal.
fn choose<T>(
    modules_dir: &Path,
    falls_back: bool,
    mut load: impl FnMut(&Path) -> Result<T, Refusal>,
) -> Result<Chosen<T>, String> {
    let versions = layout::folder(modules_dir);
    let slots = Slots::load(&versions).map_err(|error| {
        format!(
            r"{}\{} could not be read ({error}); the setup's Repair writes it again",
            layout::FOLDER,
            slots::FILE
        )
    })?;
    let Start::Run {
        slot,
        write,
        gave_way,
    } = slots.start(|slot| found(modules_dir, slot))
    else {
        return Err(format!(
            "the core of Retrofit {} cannot be read or does not match {}, and no intact version is left before it; \
             the setup installs it again (Repair, or Take over this copy)",
            slots.current.version,
            slots::FILE
        ));
    };
    let folder_of = |version| layout::version_dir(modules_dir, version);
    let arrival = Arrival::of(write.as_ref(), gave_way);
    let version_dir = folder_of(slot.version);
    let refused = match load(&version_dir.join(layout::CORE_FILE)) {
        Ok(core) => {
            let mut notes = vec![start_note::line(VERSION, slot.version, arrival)];
            let mut write = write;
            if gave_way.is_none() {
                match on_trial(&slots, &version_dir) {
                    Ok(note) => notes.extend(note),
                    Err(note) => {
                        notes.push(note);
                        // Leave it fresh in slots.txt so that the next start is counted.
                        write = None;
                    }
                }
            }
            let gave_up = match gave_way {
                Some((failed, GaveWay::Damaged)) => Some((
                    failed,
                    format!("{} does not match {}", layout::CORE_FILE, slots::FILE),
                )),
                Some((failed, GaveWay::Stalled)) => Some((failed, trial::reason())),
                _ => None,
            };
            // The core has loaded, so only now is a new version's first start recorded.
            notes.extend(settled(write, &versions, gave_up));
            return Ok(Chosen {
                core,
                version_dir,
                notes,
            });
        }
        Err(refused) => refused,
    };
    if !falls_back {
        return Err(refused.why);
    }
    let (version, arrival, write) = match gave_way {
        None => {
            let Some(back) = slots.give_way(GaveWay::Refused, |slot| found(modules_dir, slot))
            else {
                return Err(refused.why);
            };
            let back_from = |why| Arrival::BackFrom {
                failed: slot.version,
                why,
            };
            let version = back.current.version;
            if refused.passing {
                (version, back_from(GaveWay::Unread), None)
            } else if back.previous.is_some() {
                // The fallback has a crash marker: nothing is given up, and the next start tries the refused version
                // again.
                (version, Arrival::Running, Some(back))
            } else {
                (version, back_from(GaveWay::Refused), Some(back))
            }
        }
        // The current version faulted and Windows refuses its fallback. Load the faulted one anyway: its marker keeps
        // it switched off except for its updater, which can still fetch a version that fixes this.
        Some((current, GaveWay::Crashed)) => (current, Arrival::Running, None),
        Some(_) => return Err(refused.why),
    };
    let other_dir = folder_of(version);
    // When both are refused the problem is this PC, not the new version, so slots.txt keeps it.
    let Ok(core) = load(&other_dir.join(layout::CORE_FILE)) else {
        return Err(refused.why);
    };
    let mut notes = vec![
        start_note::line(VERSION, version, arrival),
        format!("loader: {}", refused.why),
    ];
    if let Some(write) = write {
        let gave_up = if write.previous.is_some() {
            notes.push(format!(
                "loader: {} is tried again at the next start",
                slot.version
            ));
            None
        } else {
            Some((slot.version, refused.why))
        };
        notes.extend(settled(Some(write), &versions, gave_up));
    }
    Ok(Chosen {
        core,
        version_dir: other_dir,
        notes,
    })
}

// Counts this start of the current version (folder `dir`) while it is on trial, that is, new here and with a fallback.
// Returns a note when earlier starts did not reach the main menu, or an error note when the count could not be written.
fn on_trial(slots: &Slots, dir: &Path) -> Result<Option<String>, String> {
    let before = trial::unfinished(dir);
    if slots.previous.is_none() || !(slots.fresh || before.is_some()) {
        return Ok(None);
    }
    trial::count(dir).map_err(|error| {
        format!(
            "loader: {} not written ({error}), so this start does not count",
            layout::STARTING_FILE
        )
    })?;
    let before = before.filter(|before| (1..trial::MOST).contains(before));
    Ok(before.map(|before| {
        format!(
            "loader: {} did not get the game to its main menu in the last {before} of its starts; after {} in a row \
             the version before it runs",
            slots.current.version,
            trial::MOST
        )
    }))
}

// Writes slots.txt if there is anything to write, then the crash marker of the version that `gave_up`, with its reason.
// The order matters: a marker on a version slots.txt still names reads as a fault in its code. Returns a note on
// whatever could not be written.
fn settled(
    write: Option<Slots>,
    versions: &Path,
    gave_up: Option<(Version, String)>,
) -> Option<String> {
    if let Some(note) = write.and_then(|write| unsaved(&write, versions)) {
        return Some(note);
    }
    let (version, why) = gave_up?;
    unmarked(&versions.join(version.to_string()), &why)
}

// Leaves a crash marker with `why` in `dir`, the folder of a rolled-back version. slots.txt no longer names that
// version, and the marker tells the setup the folder is Retrofit's. Returns a note when it could not be written.
fn unmarked(dir: &Path, why: &str) -> Option<String> {
    // The folder went away along with its core.
    if !dir.is_dir() {
        return None;
    }
    let marker = dir.join(layout::CRASH_MARKER_FILE);
    let error = std::fs::write(&marker, why).err()?;
    Some(format!(
        "loader: {} not written ({error})",
        marker.display()
    ))
}

// Writes slots.txt; returns a note when it could not be written.
fn unsaved(slots: &Slots, versions: &Path) -> Option<String> {
    let error = slots.save(versions).err()?;
    Some(format!(
        "loader: {} not written ({error}), so the next start decides this again",
        slots::FILE
    ))
}

// Inspects a version's folder. The hash detects damage (a truncated copy, a disk error), not an attacker: anyone who
// can write here can drop in a DLL the injector loads anyway.
fn found(modules_dir: &Path, slot: &Slot) -> Found {
    let dir = layout::version_dir(modules_dir, slot.version);
    Found {
        core: CoreFile::check(&dir.join(layout::CORE_FILE), &slot.sha256),
        crashed: dir.join(layout::CRASH_MARKER_FILE).exists(),
        stalled: trial::unfinished(&dir).is_some_and(|starts| starts >= trial::MOST),
    }
}

// The time the loader added to the game's start: reading slots.txt, hashing each core it looked at, loading the core.
fn time_note(took: Duration) -> String {
    format!(
        "loader: {} read, the core checked and loaded in {:.1} ms",
        slots::FILE,
        took.as_secs_f64() * 1000.0
    )
}

fn load_core(path: &Path) -> Result<StartFn, Refusal> {
    let wide = disk::wide(path);
    // SAFETY: `wide` is a NUL-terminated full path. The flags resolve the core's imports from its own folder or
    // System32 only, never from the game's folders.
    let module = unsafe {
        LoadLibraryExW(
            wide.as_ptr(),
            ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    };
    if module.is_null() {
        let error = io::Error::last_os_error();
        return Err(Refusal {
            why: format!("{} could not be loaded ({error})", path.display()),
            passing: disk::is_passing(&error),
        });
    }
    // SAFETY: `module` was just loaded and is never freed, and the export name is NUL-terminated.
    let Some(export) = (unsafe { GetProcAddress(module, START_SYMBOL.as_ptr().cast()) }) else {
        return Err(Refusal {
            why: format!(
                "{} has no {} export",
                path.display(),
                START_SYMBOL.to_string_lossy()
            ),
            passing: false,
        });
    };
    // SAFETY: the core exports retrofit_start with abi.rs's StartFn signature; both are plain function pointers.
    Ok(unsafe { mem::transmute::<unsafe extern "system" fn() -> isize, StartFn>(export) })
}

// The core writes the log when it runs. With no core to run, the loader writes a single line saying why, in the folder
// where the core keeps its log.
fn write_off_log(modules_dir: &Path, reason: &str) {
    let folder = layout::folder(modules_dir);
    let _ = std::fs::create_dir_all(&folder);
    let path = folder.join(layout::LOG_FILE);
    let _ = std::fs::rename(&path, folder.join(layout::PREVIOUS_LOG_FILE));
    if let Ok(mut file) = File::create(&path) {
        let line = format!(
            "{} Retrofit loader {VERSION}: off: {reason}\n",
            log_time::now()
        );
        let _ = file.write_all(line.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use retrofit_testfolder::TestFolder;
    use retrofit_update::sha256;
    use retrofit_update::version::Version;

    use super::*;

    // The loader's line for a `Slots::start` decision, as `start` writes it.
    fn note(slot: &Slot, write: Option<&Slots>, gave_way: Option<(Version, GaveWay)>) -> String {
        start_note::line(VERSION, slot.version, Arrival::of(write, gave_way))
    }

    struct Modules(TestFolder);

    impl Modules {
        fn new(name: &str) -> Self {
            let dir = TestFolder::new(name);
            fs::create_dir_all(layout::folder(&dir)).expect("the folders");
            Self(dir)
        }

        // A version folder whose core holds `bytes`, and its slot.
        fn version(&self, version: &str, bytes: &[u8]) -> Slot {
            let slot = Slot {
                version: version.parse().expect("a version"),
                sha256: sha256::hex_digest(bytes).expect("hashed"),
            };
            let dir = layout::version_dir(&self.0, slot.version);
            fs::create_dir_all(&dir).expect("its folder");
            fs::write(dir.join(layout::CORE_FILE), bytes).expect("its core");
            slot
        }

        fn fault(&self, version: &str) {
            let dir = layout::folder(&self.0).join(version);
            fs::write(dir.join(layout::CRASH_MARKER_FILE), b"fault").expect("a marker");
        }

        fn log(&self) -> String {
            fs::read_to_string(layout::folder(&self.0).join(layout::LOG_FILE)).expect("a log")
        }
    }

    #[test]
    fn a_version_folder_is_read_for_its_core_and_marker() {
        let modules = Modules::new("found");
        let slot = modules.version("0.4.1", b"core bytes");
        assert_eq!(
            found(&modules.0, &slot),
            Found {
                core: CoreFile::Intact,
                crashed: false,
                stalled: false
            }
        );
        let dir = layout::version_dir(&modules.0, slot.version);
        fs::write(dir.join(layout::CRASH_MARKER_FILE), b"fault").expect("a marker");
        fs::write(dir.join(layout::CORE_FILE), b"core bytes, changed").expect("changed bytes");
        fs::write(dir.join(layout::STARTING_FILE), b"3").expect("a count");
        assert_eq!(
            found(&modules.0, &slot),
            Found {
                core: CoreFile::Damaged,
                crashed: true,
                stalled: true
            }
        );
        let missing = Slot {
            version: "0.9.0".parse().expect("a version"),
            ..slot
        };
        assert_eq!(found(&modules.0, &missing).core, CoreFile::Damaged);
    }

    #[test]
    fn with_no_retrofit_folder_the_off_log_makes_it() {
        let modules = Modules::new("no-folder");
        fs::remove_dir_all(layout::folder(&modules.0)).expect("the folder gone");
        let missing = start(&modules.0).expect_err("no slots.txt");
        write_off_log(&modules.0, &missing);
        assert!(modules.log().contains(&format!(": off: {missing}")));
    }

    #[test]
    fn with_no_slots_or_no_intact_core_the_log_says_why_and_the_session_before_is_kept() {
        let modules = Modules::new("off");
        let folder = layout::folder(&modules.0);
        fs::write(folder.join(layout::LOG_FILE), "the session before\n").expect("an old log");
        let missing = start(&modules.0).expect_err("no slots.txt");
        write_off_log(&modules.0, &missing);
        assert!(
            missing.starts_with(r"Retrofit\slots.txt could not be read"),
            "{missing}"
        );
        assert!(
            modules
                .log()
                .contains(&format!("Retrofit loader {VERSION}: off: {missing}"))
        );
        assert_eq!(
            fs::read_to_string(folder.join(layout::PREVIOUS_LOG_FILE)).expect("the old log"),
            "the session before\n"
        );
        assert!(
            !modules.0.join(layout::LOG_FILE).exists(),
            "nothing beside the loader"
        );

        let slot = modules.version("0.4.0", b"core");
        Slots::installed(Slot {
            sha256: sha256::hex_digest(b"other").expect("hashed"),
            ..slot
        })
        .save(&layout::folder(&modules.0))
        .expect("slots");
        let damaged = start(&modules.0).expect_err("a damaged core");
        assert!(damaged.contains("does not match slots.txt"), "{damaged}");
    }

    struct Case {
        falls_back: bool,
        refused: &'static [&'static str],
        passing: bool,
        // Prepares the folder before the start.
        before: fn(&Modules),
    }

    const RELEASE: Case = Case {
        falls_back: true,
        refused: &["0.4.1"],
        passing: false,
        before: |_| {},
    };

    struct Outcome {
        slots: Slots,
        chosen: Result<Chosen<()>, String>,
        marker: Option<String>,
    }

    // Stages 0.4.1 over 0.4.0 in a fresh folder and runs `choose` with Windows refusing the listed versions.
    fn choose_refusing(name: &str, case: &Case) -> Outcome {
        let modules = Modules::new(name);
        let installed = modules.version("0.4.0", b"old core");
        let new = modules.version("0.4.1", b"new core");
        let versions = layout::folder(&modules.0);
        let staged = Slots::installed(installed)
            .stage(new, true)
            .expect("staged");
        staged.save(&versions).expect("slots");
        (case.before)(&modules);
        let chosen = choose(&modules.0, case.falls_back, |core| {
            let version = core.parent().and_then(Path::file_name).expect("a folder");
            match case.refused.iter().find(|name| version == **name) {
                Some(name) => Err(Refusal {
                    why: format!("{name} refused"),
                    passing: case.passing,
                }),
                None => Ok(()),
            }
        });
        Outcome {
            slots: Slots::load(&versions).expect("slots"),
            chosen,
            marker: fs::read_to_string(versions.join("0.4.1").join(layout::CRASH_MARKER_FILE)).ok(),
        }
    }

    #[test]
    fn a_release_falls_back_from_a_new_version_windows_will_not_load() {
        let Outcome {
            slots,
            chosen,
            marker,
        } = choose_refusing("falls-back", &RELEASE);
        assert_eq!(marker.as_deref(), Some("0.4.1 refused"));
        let chosen = chosen.unwrap_or_else(|why| panic!("{why}"));
        assert!(chosen.version_dir.ends_with("0.4.0"));
        assert_eq!(
            chosen.notes,
            [
                format!(
                    "loader {VERSION}: core 0.4.0, back from 0.4.1: Windows would not load it; 0.4.1 is not applied again"
                ),
                "loader: 0.4.1 refused".to_owned()
            ]
        );
        assert_eq!(slots.current.version, "0.4.0".parse().expect("a version"));
        assert_eq!(slots.previous, None);
        assert_eq!(slots.highest, "0.4.1".parse().expect("a version"));
    }

    #[test]
    fn a_passing_refusal_costs_the_new_version_one_start() {
        let Outcome {
            slots,
            chosen,
            marker,
        } = choose_refusing(
            "passing",
            &Case {
                passing: true,
                ..RELEASE
            },
        );
        let chosen = chosen.unwrap_or_else(|why| panic!("{why}"));
        assert!(chosen.version_dir.ends_with("0.4.0"));
        assert_eq!(
            chosen.notes,
            [
                format!(
                    "loader {VERSION}: core 0.4.0, as 0.4.1's file could not be read this time"
                ),
                "loader: 0.4.1 refused".to_owned()
            ]
        );
        assert_eq!(slots.current.version, "0.4.1".parse().expect("a version"));
        assert!(slots.fresh, "it has not started here yet");
        assert!(slots.previous.is_some());
        assert_eq!(marker, None);
    }

    #[test]
    fn a_new_version_has_started_once_it_loaded() {
        let outcome = choose_refusing(
            "loads",
            &Case {
                refused: &[],
                ..RELEASE
            },
        );
        let chosen = outcome.chosen.unwrap_or_else(|why| panic!("{why}"));
        assert!(chosen.version_dir.ends_with("0.4.1"));
        assert_eq!(
            chosen.notes,
            [format!("loader {VERSION}: core 0.4.1, new here")]
        );
        assert!(!outcome.slots.fresh && outcome.slots.previous.is_some());
    }

    #[test]
    fn a_damaged_version_leaves_its_marker_as_a_refused_one_does() {
        let outcome = choose_refusing(
            "damaged",
            &Case {
                refused: &[],
                before: |modules| {
                    modules.version("0.4.1", b"other bytes");
                },
                ..RELEASE
            },
        );
        let chosen = outcome.chosen.unwrap_or_else(|why| panic!("{why}"));
        assert!(chosen.version_dir.ends_with("0.4.0"));
        assert_eq!(
            outcome.marker.as_deref(),
            Some("retrofit_core.dll does not match slots.txt")
        );
        assert_eq!(outcome.slots.previous, None);
    }

    // 0.4.1 staged over 0.4.0. `next` runs one start and returns the version that ran and the loader's notes.
    struct Starts {
        modules: Modules,
        versions: PathBuf,
    }

    impl Starts {
        fn of_a_new_version(name: &str) -> Self {
            let modules = Modules::new(name);
            let installed = modules.version("0.4.0", b"old core");
            let new = modules.version("0.4.1", b"new core");
            let versions = layout::folder(&modules.0);
            let staged = Slots::installed(installed)
                .stage(new, true)
                .expect("staged");
            staged.save(&versions).expect("slots");
            Self { modules, versions }
        }

        fn next(&self) -> (String, Vec<String>) {
            let chosen =
                choose(&self.modules.0, true, |_| Ok(())).unwrap_or_else(|why| panic!("{why}"));
            let version = chosen.version_dir.file_name().expect("a version's folder");
            (version.to_string_lossy().into_owned(), chosen.notes)
        }

        fn slots(&self) -> Slots {
            Slots::load(&self.versions).expect("slots")
        }
    }

    #[test]
    fn a_new_version_that_never_gets_to_the_menu_gives_way_after_three_starts() {
        let starts = Starts::of_a_new_version("stalled");
        assert_eq!(starts.next().0, "0.4.1");
        for before in [1, 2] {
            let (version, notes) = starts.next();
            assert_eq!(version, "0.4.1");
            let said = format!("in the last {before} of its starts");
            assert!(notes.iter().any(|note| note.contains(&said)), "{notes:?}");
        }
        let (version, notes) = starts.next();
        assert_eq!(version, "0.4.0");
        assert!(
            notes[0].contains("back from 0.4.1: the game did not get to its main menu"),
            "{notes:?}"
        );
        let slots = starts.slots();
        assert_eq!(slots.current.version.to_string(), "0.4.0");
        assert_eq!(slots.previous, None);
        let marker = starts
            .versions
            .join("0.4.1")
            .join(layout::CRASH_MARKER_FILE);
        let marker = fs::read_to_string(marker).expect("the setup knows the folder by it");
        assert!(marker.contains("main menu in 3 starts"), "{marker}");
        assert_eq!(starts.next().0, "0.4.0", "for good");
    }

    #[test]
    fn a_version_started_again_by_the_player_has_three_more_starts_and_the_same_way_back() {
        let starts = Starts::of_a_new_version("started-again");
        let dir = starts.versions.join("0.4.1");
        let new = starts.slots().current;
        for _ in 0..2 {
            for _ in 0..trial::MOST {
                assert_eq!(starts.next().0, "0.4.1");
                assert!(!dir.join(layout::CRASH_MARKER_FILE).exists());
            }
            assert_eq!(starts.next().0, "0.4.0");
            assert!(trial::gave_up(&dir), "the menu's button offers it");
            // What the button does (the core's `update::retry`).
            fs::remove_file(dir.join(layout::CRASH_MARKER_FILE)).expect("the marker");
            let again = starts.slots().again(new.clone());
            again.save(&starts.versions).expect("slots");
            // A crash before the old count is cleared costs one more rollback, after which the version is offered
            // again.
            assert_eq!(starts.next().0, "0.4.0");
            assert!(trial::gave_up(&dir));
            fs::remove_file(dir.join(layout::CRASH_MARKER_FILE)).expect("the marker");
            again.save(&starts.versions).expect("slots");
            trial::pass(&dir).expect("the count");
        }
        starts.next();
        trial::pass(&dir).expect("the core's word at the menu");
        assert_eq!(starts.next().0, "0.4.1", "this time it works");
        assert!(!trial::gave_up(&dir));
    }

    #[test]
    fn a_version_that_got_to_the_menu_once_is_never_counted_again() {
        let starts = Starts::of_a_new_version("passed");
        let dir = starts.versions.join("0.4.1");
        starts.next();
        starts.next();
        trial::pass(&dir).expect("the core's word at the menu");
        for _ in 0..10 {
            let (version, notes) = starts.next();
            assert_eq!(version, "0.4.1");
            assert_eq!(notes, [format!("loader {VERSION}: core 0.4.1")]);
        }
        assert_eq!(trial::unfinished(&dir), None);
    }

    #[test]
    fn a_version_with_none_before_it_is_not_on_trial() {
        let starts = Starts::of_a_new_version("alone");
        let alone = Slots {
            previous: None,
            ..starts.slots()
        };
        alone.save(&starts.versions).expect("slots");
        starts.next();
        assert_eq!(trial::unfinished(&starts.versions.join("0.4.1")), None);
    }

    #[test]
    fn a_count_that_cannot_be_written_is_said_and_the_trial_waits_for_one_that_can() {
        let starts = Starts::of_a_new_version("uncounted");
        let file = starts.versions.join("0.4.1").join(layout::STARTING_FILE);
        fs::create_dir(&file).expect("a folder in its way");
        for _ in 0..5 {
            let (version, notes) = starts.next();
            assert_eq!(version, "0.4.1");
            assert!(
                notes
                    .iter()
                    .any(|note| note.contains("this start does not count")),
                "{notes:?}"
            );
        }
        assert!(starts.slots().fresh, "still new here");
        fs::remove_dir(&file).expect("out of the way");
        starts.next();
        assert_eq!(
            trial::unfinished(&starts.versions.join("0.4.1")),
            Some(1),
            "on trial at last"
        );
    }

    // The fallback faulted once: its marker keeps it off, but its updater can still fetch a version that fixes both.
    #[test]
    fn a_refused_version_gives_way_even_to_one_that_faulted() {
        for (name, passing) in [("faulted", false), ("faulted-passing", true)] {
            let outcome = choose_refusing(
                name,
                &Case {
                    passing,
                    before: |modules| modules.fault("0.4.0"),
                    ..RELEASE
                },
            );
            let chosen = outcome.chosen.unwrap_or_else(|why| panic!("{why}"));
            assert!(chosen.version_dir.ends_with("0.4.0"));
            let current = if passing { "0.4.1" } else { "0.4.0" };
            assert_eq!(outcome.slots.current.version.to_string(), current);
            assert!(outcome.slots.previous.is_some());
            assert_eq!(outcome.marker, None);
        }
    }

    #[test]
    fn a_version_refused_over_one_that_faulted_is_tried_at_every_start_until_it_loads() {
        let modules = Modules::new("refused-a-while");
        let faulted = modules.version("0.4.0", b"old core");
        let new = modules.version("0.4.1", b"new core");
        modules.fault("0.4.0");
        let versions = layout::folder(&modules.0);
        let staged = Slots::installed(faulted).stage(new, true).expect("staged");
        staged.save(&versions).expect("slots");
        let start = |refuses: bool| {
            let chosen = choose(&modules.0, true, |core| {
                if refuses && core.parent().is_some_and(|dir| dir.ends_with("0.4.1")) {
                    return Err(Refusal {
                        why: "0.4.1 refused".to_owned(),
                        passing: false,
                    });
                }
                Ok(())
            });
            let slots = Slots::load(&versions).expect("slots");
            (chosen.unwrap_or_else(|why| panic!("{why}")), slots)
        };
        for _ in 0..3 {
            let (chosen, slots) = start(true);
            assert!(chosen.version_dir.ends_with("0.4.0"));
            // The updater stages over the version slots.txt names as current, and no other.
            assert_eq!(slots.current.version.to_string(), "0.4.0");
        }
        let (chosen, slots) = start(false);
        assert!(chosen.version_dir.ends_with("0.4.1"));
        assert_eq!(slots.current.version.to_string(), "0.4.1");
        assert_eq!(slots.previous, None);
    }

    #[test]
    fn a_choice_slots_txt_could_not_take_is_said_and_made_again() {
        let outcome = choose_refusing(
            "unsaved",
            &Case {
                before: |modules| {
                    let temporary = layout::folder(&modules.0).join(slots::TEMP_FILE);
                    fs::create_dir(temporary).expect("a folder in its way");
                },
                ..RELEASE
            },
        );
        let chosen = outcome.chosen.unwrap_or_else(|why| panic!("{why}"));
        assert!(chosen.version_dir.ends_with("0.4.0"));
        let last = chosen.notes.last().expect("a note");
        assert!(last.contains("the next start decides this again"), "{last}");
        assert_eq!(outcome.slots.current.version.to_string(), "0.4.1");
    }

    #[test]
    fn with_nothing_to_fall_back_to_the_new_version_stays_current_and_the_refusal_is_named() {
        let cases = [
            (
                "test-build",
                Case {
                    falls_back: false,
                    ..RELEASE
                },
            ),
            (
                "both-refused",
                Case {
                    refused: &["0.4.0", "0.4.1"],
                    ..RELEASE
                },
            ),
            (
                "previous-damaged",
                Case {
                    before: |modules| {
                        modules.version("0.4.0", b"other bytes");
                    },
                    ..RELEASE
                },
            ),
        ];
        for (name, case) in cases {
            let Outcome {
                slots,
                chosen,
                marker,
            } = choose_refusing(name, &case);
            assert_eq!(chosen.err().as_deref(), Some("0.4.1 refused"), "{name}");
            assert_eq!(slots.current.version, "0.4.1".parse().expect("a version"));
            assert!(slots.previous.is_some(), "{name}");
            assert_eq!(marker, None, "{name}");
        }
    }

    #[test]
    fn a_version_that_faulted_loads_again_when_the_one_before_it_is_refused() {
        let case = Case {
            refused: &["0.4.0"],
            before: |modules| modules.fault("0.4.1"),
            ..RELEASE
        };
        let outcome = choose_refusing("faulted-then-refused", &case);
        let chosen = outcome.chosen.unwrap_or_else(|why| panic!("{why}"));
        assert!(chosen.version_dir.ends_with("0.4.1"));
        assert_eq!(
            chosen.notes,
            [
                format!("loader {VERSION}: core 0.4.1"),
                "loader: 0.4.0 refused".to_owned()
            ]
        );
        assert_eq!(outcome.slots.current.version.to_string(), "0.4.1");
        assert!(outcome.slots.previous.is_some());
        assert_eq!(outcome.marker.as_deref(), Some("fault"));

        let test_build = Case {
            falls_back: false,
            ..case
        };
        let outcome = choose_refusing("faulted-then-refused-test", &test_build);
        assert_eq!(outcome.chosen.err().as_deref(), Some("0.4.0 refused"));
    }

    #[test]
    fn a_core_that_is_not_a_dll_is_named_and_has_not_started() {
        let modules = Modules::new("not-dll");
        let installed = modules.version("0.4.0", b"old core");
        let new = modules.version("0.4.1", b"not a DLL");
        let versions = layout::folder(&modules.0);
        let staged = Slots::installed(installed)
            .stage(new, true)
            .expect("staged");
        staged.save(&versions).expect("slots");
        let refused = start(&modules.0).expect_err("not a DLL");
        assert!(
            refused.contains("retrofit_core.dll could not be loaded"),
            "{refused}"
        );
        assert_eq!(Slots::load(&versions).expect("slots"), staged);
    }

    #[test]
    fn the_note_says_which_core_runs_and_why() {
        let slot = |text: &str| Slot {
            version: text.parse().expect("a version"),
            sha256: sha256::hex_digest(text.as_bytes()).expect("hashed"),
        };
        let installed = Slots::installed(slot("0.4.0"));
        let staged = installed.stage(slot("0.4.1"), true).expect("staged");
        let back = |why| {
            note(
                &slot("0.4.0"),
                Some(&installed),
                Some((slot("0.4.1").version, why)),
            )
        };
        let v = VERSION;
        assert_eq!(
            note(&slot("0.4.0"), None, None),
            format!("loader {v}: core 0.4.0")
        );
        assert_eq!(
            note(&slot("0.4.1"), Some(&staged), None),
            format!("loader {v}: core 0.4.1, new here")
        );
        assert_eq!(
            back(GaveWay::Crashed),
            format!(
                "loader {v}: core 0.4.0, back from 0.4.1: it faulted in its own code; 0.4.1 is not applied again"
            )
        );
        assert!(back(GaveWay::Damaged).contains("its file does not match slots.txt"));
        assert!(back(GaveWay::Stalled).contains("did not get to its main menu in 3 starts"));
        assert_eq!(
            back(GaveWay::Unread),
            format!("loader {v}: core 0.4.0, as 0.4.1's file could not be read this time")
        );
    }

    #[test]
    fn the_time_note_gives_milliseconds_to_a_tenth() {
        assert_eq!(
            time_note(Duration::from_micros(1_849)),
            "loader: slots.txt read, the core checked and loaded in 1.8 ms"
        );
    }
}
