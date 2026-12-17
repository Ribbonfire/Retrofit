//! The loaded game exe, the places discovery found in it and whether Retrofit loaded early or late. All of it is
//! worked out once and shared by every install, along with the log text for a place that was not found.

use std::ptr;
use std::sync::OnceLock;
use std::time::Instant;

use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::game::build;
use crate::game::discover::{self, Discovery, Missing, Why};
use crate::game::image::{Identity, Image};
use crate::late_load::{self, LoadTime};
use crate::{log, module};

/// The loaded exe and what discovery found in it.
pub struct Game {
    pub image: Image,
    pub places: &'static Discovery,
    /// A build Retrofit was made against (`build::name_of`).
    pub known_build: bool,
    /// When Retrofit loaded. After a late load the game's threads are running, so only a vtable slot or a single
    /// opcode byte may change.
    pub load: LoadTime,
}

impl Game {
    /// Fails on a late load; `patches` names what the caller would have written.
    pub fn early_for(&self, patches: &str) -> Result<(), String> {
        match self.load {
            LoadTime::Early => Ok(()),
            LoadTime::Late => Err(format!("it patches {patches}, which a late load cannot do")),
        }
    }
}

/// Runs discovery over the loaded exe. It runs once, before anything is patched, so every place still holds the game's
/// own bytes. The log line gives the time it took and the page faults it cost.
pub fn discover_game() -> Option<Game> {
    static PLACES: OnceLock<Discovery> = OnceLock::new();
    let Some((image, identity)) = exe_image() else {
        log::line(
            "discovery: off, the exe's headers could not be read, so nothing that needs a place goes in",
        );
        return None;
    };
    let faults_before = page_faults();
    let started = Instant::now();
    let places = PLACES.get_or_init(|| discover::discover(&image));
    let elapsed = started.elapsed();
    let faults = faults_before
        .zip(page_faults())
        .map(|(before, after)| after.saturating_sub(before));
    log::line(&discovery_line(
        identity,
        (places.accepted, places.functions),
        elapsed.as_secs_f64() * 1000.0,
        faults,
    ));
    let threads = late_load::thread_count();
    let load = late_load::judge(threads);
    log::line(&load_time_line(load, threads));
    Some(Game {
        image,
        places,
        known_build: build::name_of(identity).is_some(),
        load,
    })
}

// `faults` counts the whole process's page faults over that time; on a late load other threads add theirs.
fn discovery_line(
    identity: Identity,
    (accepted, functions): (usize, usize),
    milliseconds: f64,
    faults: Option<u32>,
) -> String {
    let game = build::name_of(identity).map_or_else(
        || {
            format!(
                "a game build Retrofit was not made against (link time stamp {:#010x}, image size {:#x})",
                identity.time_date_stamp, identity.size_of_image
            )
        },
        |name| format!("game {name}"),
    );
    let faults = faults.map_or_else(String::new, |faults| {
        format!(", the process taking {faults} page faults meanwhile")
    });
    format!(
        "discovery: {game}, {accepted} of {functions} functions found in {milliseconds:.1} ms{faults}"
    )
}

/// The test binary standing in for the game. Discovery finds none of the game's functions in it.
#[cfg(test)]
pub fn test_game() -> Game {
    let (image, _) = exe_image().expect("the test binary's headers are readable");
    let places = Box::leak(Box::new(discover::discover(&image)));
    Game {
        image,
        places,
        known_build: false,
        load: LoadTime::Early,
    }
}

/// Why a place was not found. When another module has hooked the slot or detoured the call, its file name is added.
pub fn missing_reason(missing: &Missing) -> String {
    let owner = match missing.why {
        Why::SlotHolds(found) | Why::BranchOut { target: found, .. } => {
            usize::try_from(found).ok().and_then(module_file_name)
        }
        _ => None,
    };
    match owner {
        Some(owner) => format!("{missing} (in {owner})"),
        None => missing.to_string(),
    }
}

/// The file name of the module containing `address`, such as whoever replaced the game's function in a slot.
pub fn module_file_name(address: usize) -> Option<String> {
    module::containing(address).and_then(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
    })
}

fn load_time_line(load: LoadTime, threads: Option<usize>) -> String {
    let count = threads.map_or_else(|| "an unknown number of".to_owned(), |n| n.to_string());
    match load {
        LoadTime::Early => {
            format!("load: early, {count} threads in the process: code patches are safe")
        }
        LoadTime::Late => format!(
            "load: late, {count} threads in the process: code patches are not safe, only the vtable slot is"
        ),
    }
}

fn exe_image() -> Option<(Image, Identity)> {
    // SAFETY: a null name asks for the exe, which outlives every DLL in the process.
    let exe = unsafe { GetModuleHandleW(ptr::null()) };
    // SAFETY: the exe's base address; the exe stays loaded.
    let image = unsafe { Image::loaded(exe.cast_const().cast()) }?;
    let identity = image.identity()?;
    Some((image, identity))
}

fn page_faults() -> Option<u32> {
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: u32::try_from(size_of::<PROCESS_MEMORY_COUNTERS>()).ok()?,
        ..PROCESS_MEMORY_COUNTERS::default()
    };
    // SAFETY: the current-process pseudo handle and a counters struct whose `cb` matches its size.
    let read = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    (read != 0).then_some(counters.PageFaultCount)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_discovery_line_names_the_game_the_count_the_time_and_the_page_faults() {
        let known = Identity {
            time_date_stamp: 0x6b21_7278,
            size_of_image: 0x01c5_9000,
        };
        assert_eq!(
            discovery_line(known, (24, 24), 5.84, Some(412)),
            "discovery: game 1.1.0.915, 24 of 24 functions found in 5.8 ms, the process taking 412 page faults \
             meanwhile"
        );
        let unknown = Identity {
            time_date_stamp: 0x6aed_d96a,
            ..known
        };
        assert_eq!(
            discovery_line(unknown, (20, 24), 118.0, None),
            "discovery: a game build Retrofit was not made against (link time stamp 0x6aedd96a, image size \
             0x1c59000), 20 of 24 functions found in 118.0 ms"
        );
    }

    #[test]
    fn this_process_reports_its_page_faults() {
        let before = page_faults().expect("the test process can read its own counters");
        // 4 MiB is past the heap's large-block threshold: fresh pages, each faulting on its first write.
        let touched = std::hint::black_box(vec![1u8; 1 << 22]);
        assert!(touched.iter().all(|&byte| byte == 1));
        assert!(page_faults().expect("readable again") > before);
    }

    #[test]
    fn the_load_line_says_the_count_and_what_a_late_load_gives_up() {
        assert_eq!(
            load_time_line(LoadTime::Early, Some(4)),
            "load: early, 4 threads in the process: code patches are safe"
        );
        assert_eq!(
            load_time_line(LoadTime::Late, Some(120)),
            "load: late, 120 threads in the process: code patches are not safe, only the vtable slot is"
        );
        assert_eq!(
            load_time_line(LoadTime::Late, None),
            "load: late, an unknown number of threads in the process: code patches are not safe, only the \
             vtable slot is"
        );
    }

    #[test]
    fn a_late_load_refuses_a_code_patch_and_says_what_it_was() {
        let mut game = test_game();
        assert_eq!(game.early_for("the lookup's code"), Ok(()));
        game.load = LoadTime::Late;
        assert_eq!(
            game.early_for("the lookup's code"),
            Err("it patches the lookup's code, which a late load cannot do".to_owned())
        );
    }

    #[test]
    fn a_place_another_mod_holds_names_the_module() {
        let in_this_binary = Missing {
            what: "addManifoldsToIslands",
            why: Why::SlotHolds(discovery_line as *const () as u64),
        };
        let reason = missing_reason(&in_this_binary);
        assert!(reason.starts_with(&in_this_binary.to_string()), "{reason}");
        assert!(reason.ends_with(".exe)"), "{reason}");
        let detoured = Missing {
            what: "RotationalJoint::vf27",
            why: Why::BranchOut {
                site: 0x10,
                target: discovery_line as *const () as u64,
            },
        };
        let reason = missing_reason(&detoured);
        assert!(reason.starts_with(&detoured.to_string()), "{reason}");
        assert!(reason.ends_with(".exe)"), "{reason}");
        let unhooked = Missing {
            what: "getIsland",
            why: Why::Changed(0x112_8030),
        };
        assert_eq!(missing_reason(&unhooked), unhooked.to_string());
    }
}
