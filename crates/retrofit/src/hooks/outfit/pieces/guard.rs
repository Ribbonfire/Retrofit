//! Crash guard for community skins. The game reads a skin's meshes with its own Assimp, and no check of ours makes that
//! safe for every file, so a skin whose mesh crashes the game would crash it at every start.
//!
//! The character part load's two calls that take a path (`build::PiecePartSites`: the load by path and the load by id;
//! its other calls load fixed game files) are retargeted. While a piece of a skin loads, the skin's line is in
//! `DLLModules\Retrofit\skins-loading.txt`, and the line is removed once the load returns. A line still there at the
//! next start means the game ended inside that load, and the skin goes on the quarantine list
//! (`retrofit_skins::quarantine`). Loads are counted per skin, so with loads on several threads the line stays until
//! the last one returns. The file is rewritten through a staged copy renamed over it, so a crash mid-write leaves the
//! lines it held. The kill switch leaves the guard on: the skins' pieces stay in the menu, and so do their loads.

use std::fs;
use std::io;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use retrofit_skins::quarantine::Entry;
use retrofit_update::layout;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

use super::skin_files;
use crate::game::build::PiecePartSites;
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::msvc::MsvcString;
use crate::log;
use crate::module::Pinned;
use crate::patch::call;

/// `(owner, Part** out, const std::string* path, bool)`, returning `out`.
type LoadFn = unsafe extern "C-unwind" fn(
    owner: *mut u8,
    out: *mut usize,
    path: *const MsvcString,
    flag: u8,
) -> *mut usize;

static GUARD: OnceLock<Guard> = OnceLock::new();
/// Whether a failed write of the marker has been logged.
static UNWRITTEN: AtomicBool = AtomicBool::new(false);

/// A skin the guard watches for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guarded {
    item: u64,
    /// The start of every rend path of the skin, as the game reads it.
    prefix: String,
    /// The skin's line in the marker.
    line: String,
}

impl Guarded {
    /// Skin item `item`, whose line in the marker is `entry`'s.
    pub fn new(item: u64, entry: &Entry) -> Self {
        Self {
            item,
            prefix: format!("{}{item}_", skin_files::rend_prefix()),
            line: entry.line(),
        }
    }
}

struct Watched {
    skin: Guarded,
    /// How many loads of it are running.
    loading: usize,
    /// Whether its first load has been logged.
    said: bool,
}

struct Guard {
    load: LoadFn,
    /// The start of every skin's rend path; a load of any other file takes no lock.
    rends: String,
    /// Only added to, so a skin keeps its index.
    skins: Mutex<Vec<Watched>>,
    marker: Marker,
    /// The thread that installed the guard, the one process attach runs on.
    attach_thread: u32,
}

/// The marker in Retrofit's folder, and the staged copy each write goes through.
struct Marker {
    file: PathBuf,
    staged: PathBuf,
}

impl Marker {
    fn in_folder(folder: &Path) -> Self {
        Self {
            file: folder.join(layout::SKINS_LOADING_FILE),
            staged: folder.join(layout::SKINS_LOADING_STAGED_FILE),
        }
    }
}

/// Retargets the part load's two calls to the detour, which marks the loads of each skin it is told to `watch` in the
/// marker in `folder` (`DLLModules\Retrofit`); `_pinned` keeps the detour loaded for good.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs those calls yet
/// (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &PiecePartSites,
    folder: &Path,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let load = address(sites.load.rva)?;
    let calls = (sites.load_calls.iter())
        .map(|site| address(site.rva).map(|at| at as *mut u8))
        .collect::<Result<Vec<_>, _>>()?;
    // SAFETY: the game function discovery matched against the reference body, of the type named.
    let game_load = unsafe { mem::transmute::<usize, LoadFn>(load) };
    GUARD
        .set(Guard::new(game_load, folder))
        .map_err(|_| InstallError::AlreadyInstalled)?;
    let detour: LoadFn = load_detour;
    // SAFETY: verified calls in the exe's code, which stays loaded; no thread runs them yet (the caller's contract);
    // the detour takes the load's arguments and passes them on.
    unsafe { call::retarget_all(&calls, load, detour as usize) }
        .map_err(InstallError::at("the part load's calls"))
}

/// Marks `skin`'s loads from now on.
pub fn watch(skin: Guarded) {
    if let Some(guard) = GUARD.get() {
        guard.watch(skin);
    }
}

// # Safety
// Called from one of the load's two call sites, with its arguments; `path` is the game's live string.
unsafe extern "C-unwind" fn load_detour(
    owner: *mut u8,
    out: *mut usize,
    path: *const MsvcString,
    flag: u8,
) -> *mut usize {
    // The detour is reached only through calls retargeted after GUARD was set.
    let guard = GUARD.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the game's string, alive for the call (the caller's contract).
    let Some(marked) = guard.enter(unsafe { (*path).bytes() }) else {
        // SAFETY: the game's own call, passed through with its own arguments.
        return unsafe { (guard.load)(owner, out, path, flag) };
    };
    let index = marked.index;
    let started = Instant::now();
    // SAFETY: as above; the mark is taken off when `marked` drops, an exception unwinding through here included.
    let loaded = unsafe { (guard.load)(owner, out, path, flag) };
    drop(marked);
    guard.say_first(index, started);
    loaded
}

/// Whether `path` starts with `prefix`, in any case.
fn lies_under(path: &[u8], prefix: &str) -> bool {
    (path.get(..prefix.len())).is_some_and(|start| start.eq_ignore_ascii_case(prefix.as_bytes()))
}

/// The marker's text for the skins with a load running, in their order; `None` when no load runs.
fn marker_text(skins: &[Watched]) -> Option<String> {
    let text: String = (skins.iter())
        .filter(|watched| watched.loading > 0)
        .map(|watched| format!("{}\n", watched.skin.line))
        .collect();
    (!text.is_empty()).then_some(text)
}

/// Writes the marker, through its staged copy renamed over it, or removes it when no load runs. One that cannot be
/// removed is emptied: left as it is, it would put a skin that loaded well on the quarantine list.
fn write_marker(marker: &Marker, text: Option<&str>) -> io::Result<()> {
    match text {
        Some(text) => {
            fs::write(&marker.staged, text)?;
            fs::rename(&marker.staged, &marker.file)
        }
        None => match fs::remove_file(&marker.file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => fs::write(&marker.file, ""),
            _ => Ok(()),
        },
    }
}

/// Keeps a skin's load in the marker until dropped.
struct Marked<'a> {
    guard: &'a Guard,
    index: usize,
}

impl Drop for Marked<'_> {
    fn drop(&mut self) {
        self.guard.count(self.index, false);
    }
}

impl Guard {
    fn new(load: LoadFn, folder: &Path) -> Self {
        Self {
            load,
            rends: skin_files::rend_prefix(),
            skins: Mutex::new(Vec::new()),
            marker: Marker::in_folder(folder),
            // SAFETY: no arguments, no preconditions.
            attach_thread: unsafe { GetCurrentThreadId() },
        }
    }

    fn skins(&self) -> MutexGuard<'_, Vec<Watched>> {
        self.skins.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn watch(&self, skin: Guarded) {
        let mut skins = self.skins();
        if skins.iter().all(|watched| watched.skin != skin) {
            skins.push(Watched {
                skin,
                loading: 0,
                said: false,
            });
        }
    }

    // Enters the load of `path` in the marker when it is a skin's.
    fn enter(&self, path: &[u8]) -> Option<Marked<'_>> {
        if !lies_under(path, &self.rends) {
            return None;
        }
        let index =
            (self.skins().iter()).position(|watched| lies_under(path, &watched.skin.prefix))?;
        self.count(index, true);
        Some(Marked { guard: self, index })
    }

    // Counts a load of skin `index` in or out, and rewrites the marker when the skin's line appears or goes. Runs
    // under the lock, so the writes of two loads keep their order.
    fn count(&self, index: usize, entering: bool) {
        let mut skins = self.skins();
        let Some(watched) = skins.get_mut(index) else {
            return;
        };
        let line_changed = if entering {
            watched.loading = watched.loading.saturating_add(1);
            watched.loading == 1
        } else {
            watched.loading = watched.loading.saturating_sub(1);
            watched.loading == 0
        };
        if !line_changed {
            return;
        }
        if let Err(error) = write_marker(&self.marker, marker_text(&skins).as_deref())
            && !UNWRITTEN.swap(true, Ordering::SeqCst)
        {
            log::line(&format!(
                "skins: crash guard: {} could not be written ({error}); a skin that crashes the game is not caught",
                self.marker.file.display()
            ));
        }
    }

    // Logs, once, how long skin `index`'s first load took and on which thread.
    fn say_first(&self, index: usize, started: Instant) {
        let item = match self.skins().get_mut(index) {
            Some(watched) if !watched.said => {
                watched.said = true;
                watched.skin.item
            }
            _ => return,
        };
        // SAFETY: no arguments, no preconditions.
        let thread = unsafe { GetCurrentThreadId() };
        let on = if thread == self.attach_thread {
            "on the thread that started Retrofit".to_owned()
        } else {
            format!("on thread {thread}, not the one that started Retrofit")
        };
        log::line(&format!(
            "skins: item {item}'s first piece loaded in {} ms, {on}",
            started.elapsed().as_millis()
        ));
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;
    use std::path::PathBuf;

    use retrofit_testfolder::TestFolder;

    use super::*;

    fn skin(item: u64) -> Guarded {
        Guarded::new(
            item,
            &Entry {
                item,
                stamp: 0x1f,
                folder: PathBuf::from(format!(r"D:\workshop\content\387990\{item}")),
            },
        )
    }

    /// A rend of `item`'s as the game names it.
    fn rend(item: u64) -> String {
        format!("{}{item}_0_f.rend", skin_files::rend_prefix())
    }

    #[test]
    fn a_guarded_skin_has_its_rends_prefix_and_its_quarantine_line() {
        assert_eq!(
            skin(42),
            Guarded {
                item: 42,
                prefix: format!("{}42_", skin_files::rend_prefix()),
                line: "42\t000000000000001f\tD:\\workshop\\content\\387990\\42".to_owned(),
            }
        );
    }

    #[test]
    fn a_path_is_a_skins_when_it_is_one_of_its_rends_in_any_case() {
        let folder = Folder::new("paths");
        let guard = Guard::new(never_called, &folder.0);
        guard.watch(skin(4));
        guard.watch(skin(42));
        guard.watch(skin(42));
        assert_eq!(guard.skins().len(), 2, "a skin is watched once");
        let path = |text: &str| guard.enter(text.as_bytes()).map(|marked| marked.index);
        assert_eq!(path(&rend(4)), Some(0));
        assert_eq!(path(&rend(42)), Some(1));
        assert_eq!(path(&rend(42).to_uppercase()), Some(1));
        assert_eq!(path(&rend(43)), None);
        assert_eq!(path("$GAME_DATA/Character/hat.rend"), None);
        assert_eq!(path(""), None);
    }

    /// A folder of the test's own, removed with it.
    struct Folder(TestFolder);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = TestFolder::new(name);
            Self(folder)
        }

        fn marker(&self) -> Option<String> {
            fs::read_to_string(self.0.join(layout::SKINS_LOADING_FILE)).ok()
        }
    }

    #[test]
    fn the_marker_is_written_through_its_staged_copy_and_removed() {
        let folder = Folder::new("write");
        let marker = Marker::in_folder(&folder.0);
        write_marker(&marker, Some("1\t1\tD:\\a\n")).expect("written");
        write_marker(&marker, Some("2\t2\tD:\\b\n")).expect("written over");
        assert_eq!(folder.marker().as_deref(), Some("2\t2\tD:\\b\n"));
        assert!(!marker.staged.exists(), "renamed into place");
        write_marker(&marker, None).expect("removed");
        assert_eq!(folder.marker(), None);
        write_marker(&marker, None).expect("nothing to remove");
    }

    #[test]
    fn a_marker_another_program_keeps_from_being_deleted_is_emptied() {
        use std::os::windows::fs::OpenOptionsExt;
        const SHARE_READ_WRITE: u32 = 3;

        let folder = Folder::new("held");
        let marker = Marker::in_folder(&folder.0);
        write_marker(&marker, Some("a skin's line")).expect("written");
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(SHARE_READ_WRITE)
            .open(&marker.file)
            .expect("opened");
        write_marker(&marker, None).expect("emptied");
        drop(held);
        assert_eq!(folder.marker().as_deref(), Some(""));
    }

    static SEEN: Mutex<Vec<Option<String>>> = Mutex::new(Vec::new());

    // The game's load in the detour's test: records the marker as it is while the load runs.
    unsafe extern "C-unwind" fn noting_load(
        _: *mut u8,
        out: *mut usize,
        _: *const MsvcString,
        _: u8,
    ) -> *mut usize {
        let marker = GUARD
            .get()
            .and_then(|guard| fs::read_to_string(&guard.marker.file).ok());
        SEEN.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(marker);
        out
    }

    #[test]
    fn a_skins_load_is_marked_while_it_runs_and_any_other_passes_straight_through() {
        // The test binary's only guard: no other test sets it.
        let folder = Folder::new("detour");
        let line = format!("{}\n", skin(7).line);
        assert!(GUARD.set(Guard::new(noting_load, &folder.0)).is_ok());
        watch(skin(7));
        let mut part = 0usize;
        let out = &raw mut part;
        let load = |path: &str| {
            let text = CString::new(path).expect("no NUL");
            let string = MsvcString::over(&text);
            // SAFETY: a live string; the fake load reads nothing through the pointers.
            unsafe { load_detour(std::ptr::null_mut(), out, &string, 0) }
        };
        let (returned, lines) = log::capture::lines(|| {
            [
                load(&rend(7)),
                load("$GAME_DATA/Character/hat.rend"),
                load(&rend(7)),
            ]
        });
        assert_eq!(returned, [out; 3]);
        assert_eq!(
            *SEEN.lock().unwrap_or_else(PoisonError::into_inner),
            [Some(line.clone()), None, Some(line)]
        );
        assert_eq!(folder.marker(), None, "taken out once the loads returned");
        assert!(
            matches!(&lines[..], [said] if said.starts_with("skins: item 7's first piece loaded in ")
                && said.ends_with(" ms, on the thread that started Retrofit")),
            "{lines:?}"
        );
    }

    unsafe extern "C-unwind" fn never_called(
        _: *mut u8,
        _: *mut usize,
        _: *const MsvcString,
        _: u8,
    ) -> *mut usize {
        std::ptr::null_mut()
    }

    #[test]
    fn a_skins_line_stays_until_its_last_load_returns_and_the_lines_keep_the_skins_order() {
        let folder = Folder::new("count");
        let guard = Guard::new(never_called, &folder.0);
        guard.watch(skin(1));
        guard.watch(skin(2));
        let line = |item| format!("{}\n", skin(item).line);
        let enter = |item| guard.enter(rend(item).as_bytes()).expect("a watched skin");
        let first = enter(2);
        assert_eq!(folder.marker(), Some(line(2)));
        let second = enter(2);
        let other = enter(1);
        assert_eq!(folder.marker(), Some(line(1) + &line(2)));
        drop(other);
        drop(first);
        assert_eq!(folder.marker(), Some(line(2)), "one load of it still runs");
        drop(second);
        assert_eq!(folder.marker(), None);
    }
}
