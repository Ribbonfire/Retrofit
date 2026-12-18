//! Whether the Steam account logged in is subscribed to the Workshop item. The item's folder cannot tell: Steam keeps it
//! while any account on the PC is subscribed, and for a while after the player unsubscribes.
//!
//! Steam is asked through the game's own steam_api64.dll, as the core asks it in the game, by this exe started again
//! with `FLAG`. A process of its own keeps Steam's code out of the setup, and when it ends Steam no longer takes the
//! game to be running. As administrator nothing is asked: the game's folder is one anyone may write, so none of its
//! DLLs is loaded with those rights.

use std::ffi::{CStr, OsStr, OsString, c_void};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::process::{self, Child, Command, Stdio};
use std::ptr;
use std::thread;
use std::time::{Duration, Instant};

use retrofit_update::{disk, workshop};
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};

use crate::shell;

const FLAG: &str = "--steam-item";
/// Answers at once.
const ONCE: &str = "once";
/// Answers once the account is subscribed, or after `WAIT_AT_MOST`.
const WAIT: &str = "wait";

// The process's exit codes; any other is no answer.
const YES: i32 = 10;
const NO: i32 = 11;
const NO_ANSWER: i32 = 12;

/// How long the setup waits for `ONCE`.
const ANSWER_AT_MOST: Duration = Duration::from_secs(5);
/// How long one `WAIT` process lasts: a Steam started again meanwhile, say with another account, is seen only by a new
/// one.
const WAIT_AT_MOST: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(500);

/// `k_EItemStateSubscribed` in `EItemState`.
const SUBSCRIBED: u32 = 1;

/// Whether Steam says the account is subscribed to `item`; `None` when it gave no answer. `release` is the game's
/// `Release` folder.
pub fn subscribed(release: &Path, item: u64) -> Option<bool> {
    let mut child = start(ONCE, release, item)?;
    let asked = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) if asked.elapsed() < ANSWER_AT_MOST => {
                thread::sleep(Duration::from_millis(10))
            }
            Ok(None) | Err(_) => {
                stop(&mut child);
                break None;
            }
        }
    };
    answer(code)
}

/// Waits for the account to subscribe, over any number of looks. Dropping it ends the process that asks.
pub struct Waiting {
    release: PathBuf,
    item: u64,
    asking: Option<(Child, Instant)>,
    // Steam has said no: from then on only its yes counts.
    refused: bool,
}

impl Waiting {
    /// `refused`: Steam has said already that the account is not subscribed.
    pub fn new(release: PathBuf, item: u64, refused: bool) -> Self {
        Self {
            release,
            item,
            asking: None,
            refused,
        }
    }

    /// Whether the account is subscribed by now. A Steam that cannot be asked counts as a yes, unless it said no before.
    pub fn over(&mut self) -> bool {
        let Some((child, since)) = &mut self.asking else {
            self.asking =
                start(WAIT, &self.release, self.item).map(|child| (child, Instant::now()));
            return self.asking.is_none() && !self.refused;
        };
        let code = match child.try_wait() {
            Ok(None) if since.elapsed() < WAIT_AT_MOST + ANSWER_AT_MOST => return false,
            Ok(Some(status)) => status.code(),
            // A Steam that hangs, say while it starts again: the next look asks anew.
            Ok(None) | Err(_) => {
                stop(child);
                None
            }
        };
        self.asking = None;
        self.heard(answer(code))
    }

    fn heard(&mut self, answer: Option<bool>) -> bool {
        self.refused |= answer == Some(false);
        answer.unwrap_or(!self.refused)
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        if let Some((child, _)) = &mut self.asking {
            stop(child);
        }
    }
}

fn stop(child: &mut Child) {
    // Either fails only when the process is gone already.
    let _ = child.kill();
    let _ = child.wait();
}

fn answer(code: Option<i32>) -> Option<bool> {
    match code {
        Some(YES) => Some(true),
        Some(NO) => Some(false),
        _ => None,
    }
}

fn start(mode: &str, release: &Path, item: u64) -> Option<Child> {
    if shell::is_administrator() {
        return None;
    }
    let app = workshop::APP_ID.to_string();
    Command::new(std::env::current_exe().ok()?)
        .args([OsStr::new(FLAG), OsStr::new(mode)])
        .arg(item.to_string())
        .arg(release)
        // Steam's library takes the game it speaks for from these.
        .env("SteamAppId", &app)
        .env("SteamGameId", &app)
        // Its end tells the process that the setup is gone.
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

/// Answers and ends the process when `args` ask about an item; returns otherwise.
pub fn answer_if_asked(args: &[OsString]) {
    let [flag, mode, item, release] = args else {
        return;
    };
    if flag != FLAG {
        return;
    }
    let code = match item.to_str().and_then(|item| item.parse().ok()) {
        Some(item) => ask(Path::new(release), item, mode == WAIT),
        None => NO_ANSWER,
    };
    process::exit(code);
}

fn ask(release: &Path, item: u64, wait: bool) -> i32 {
    let watching = thread::Builder::new().spawn(|| {
        let _ = io::stdin().read_to_end(&mut Vec::new());
        process::exit(NO_ANSWER);
    });
    if watching.is_err() {
        return NO_ANSWER;
    }
    let Some(steam) = Steam::start(release) else {
        return NO_ANSWER;
    };
    let started = Instant::now();
    loop {
        if steam.item_state(item) & SUBSCRIBED != 0 {
            return YES;
        }
        if !wait || started.elapsed() >= WAIT_AT_MOST {
            return NO;
        }
        thread::sleep(POLL);
    }
}

/// Steam, started through the game's steam_api64.dll; stopped when dropped.
struct Steam {
    ugc: *mut c_void,
    item_state: ItemStateFn,
    shutdown: ShutdownFn,
}

type InitFn = unsafe extern "C" fn() -> bool;
type ShutdownFn = unsafe extern "C" fn();
type UgcFn = unsafe extern "C" fn() -> *mut c_void;
type ItemStateFn = unsafe extern "C" fn(ugc: *mut c_void, item: u64) -> u32;

impl Steam {
    fn start(release: &Path) -> Option<Self> {
        let file = disk::wide(&release.join("steam_api64.dll"));
        // SAFETY: a NUL-terminated path; what the DLL imports is searched for in System32 only.
        let dll =
            unsafe { LoadLibraryExW(file.as_ptr(), ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if dll.is_null() {
            return None;
        }
        // SAFETY: each type is that export's signature in Steamworks' steam_api.h and steam_api_flat.h (SDK 1.53, whose
        // UGC interface is version 016).
        let (init, shutdown, ugc, item_state) = unsafe {
            (
                export::<InitFn>(dll, c"SteamAPI_Init")?,
                export::<ShutdownFn>(dll, c"SteamAPI_Shutdown")?,
                export::<UgcFn>(dll, c"SteamAPI_SteamUGC_v016")?,
                export::<ItemStateFn>(dll, c"SteamAPI_ISteamUGC_GetItemState")?,
            )
        };
        // SAFETY: takes nothing; called once, before any other call.
        if !unsafe { init() } {
            return None;
        }
        // SAFETY: takes nothing; Steam has started.
        let ugc = unsafe { ugc() };
        let steam = Self {
            ugc,
            item_state,
            shutdown,
        };
        (!ugc.is_null()).then_some(steam)
    }

    fn item_state(&self, item: u64) -> u32 {
        // SAFETY: the interface of a Steam that runs until `drop`, and a plain item id.
        unsafe { (self.item_state)(self.ugc, item) }
    }
}

impl Drop for Steam {
    fn drop(&mut self) {
        // SAFETY: takes nothing; `start` started Steam, and the interface goes with `self`.
        unsafe { (self.shutdown)() };
    }
}

/// # Safety
/// `F` is an `unsafe extern "C" fn` type matching the export's real signature.
unsafe fn export<F: Copy>(module: HMODULE, name: &CStr) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    // SAFETY: `name` is NUL-terminated; GetProcAddress only reads the module's export table.
    let function = unsafe { GetProcAddress(module, name.as_ptr().cast()) }?;
    // SAFETY: both are plain function pointers of the same size, and the caller vouches for `F`'s signature.
    Some(unsafe { std::mem::transmute_copy::<unsafe extern "system" fn() -> isize, F>(&function) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_two_codes_of_an_answer_are_one() {
        assert_eq!(answer(Some(YES)), Some(true));
        assert_eq!(answer(Some(NO)), Some(false));
        for code in [
            None,
            Some(0),
            Some(1),
            Some(NO_ANSWER),
            Some(-1_073_741_819),
        ] {
            assert_eq!(answer(code), None, "{code:?}");
        }
    }

    #[test]
    fn a_steam_that_cannot_be_asked_counts_as_a_yes_until_it_has_said_no() {
        let waiting = || Waiting::new(PathBuf::from("Release"), 7, false);
        assert!(waiting().heard(None));
        assert!(waiting().heard(Some(true)));
        let mut told = waiting();
        assert!(!told.heard(Some(false)));
        assert!(!told.heard(None));
        assert!(told.heard(Some(true)));
        assert!(!Waiting::new(PathBuf::from("Release"), 7, true).heard(None));
    }

    #[test]
    fn other_arguments_are_left_to_the_setup() {
        answer_if_asked(&[]);
        answer_if_asked(&["--game".into(), "folder".into()]);
        answer_if_asked(&["--game".into(), "a".into(), "b".into(), "c".into()]);
    }

    #[test]
    fn a_folder_without_steams_library_gives_no_answer() {
        assert!(Steam::start(Path::new(r"C:\no such folder")).is_none());
    }
}
