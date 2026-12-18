//! Calls into Steam through the game's own steam_api64.dll, which the game imports.
//!
//! This module reads the state of a Workshop item (`item_state`, which the Workshop binding checks), asks Steam to
//! update Retrofit's own item for the updater (`request_update`) or to fetch another player's skin
//! (`request_download`), and reads the player's Steam ID (`local_steam_id`). Subscriptions, the overlay and messages
//! between players live in the submodules.
//!
//! Steam leaves a subscribed item as it was when the game started. Asked with `DownloadItem`, it fetches a newer
//! version within seconds; an item that is already current is only checked against the Workshop. Steam answers with
//! callbacks that the game's own loop dispatches, so the updater registers none and reads the item's folder a minute
//! later. Steam's documentation says not to touch the folder before that callback, but a read in the middle of Steam's
//! writes is still safe: only a manifest whose core's SHA-256 is signed with this build's key passes the check, so a
//! half-written folder is refused and read again on the next look.
//!
//! Off the thread that runs the callbacks, Steam wants `SteamAPI_ReleaseCurrentThreadMemory` after use; it frees what
//! the calls kept for that thread.
//!
//! A Steam emulator answers for any account, so a test build bound to one account first checks that it talks to
//! Valve's Steam (`genuine`): the game's steam_api64.dll and the Steam client it loaded must both carry Valve's
//! signature.

use std::ffi::{CStr, c_void};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use retrofit_update::layout;
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::core::PCWSTR;

use crate::{authenticode, module};

pub mod messages;
pub mod overlay;
mod structs;
pub mod ugc;

const DLL_NAME: &str = "steam_api64.dll";
/// `DLL_NAME` for the wide-string API; a test keeps the two equal.
const DLL_NAME_W: PCWSTR = windows_sys::w!("steam_api64.dll");
/// The Steam client steam_api64.dll loads from Steam's folder once the game starts Steam.
const CLIENT_NAME: &str = "steamclient64.dll";
const CLIENT_NAME_W: PCWSTR = windows_sys::w!("steamclient64.dll");
/// The signer name on Valve's DLLs.
const VALVE: &str = "Valve Corp.";
/// Accessor of the UGC interface; version 016 answers through the game's own DLL.
const UGC: &CStr = c"SteamAPI_SteamUGC_v016";
const GET_ITEM_STATE: &CStr = c"SteamAPI_ISteamUGC_GetItemState";
const SUBSCRIBED_COUNT: &CStr = c"SteamAPI_ISteamUGC_GetNumSubscribedItems";
const DOWNLOAD_ITEM: &CStr = c"SteamAPI_ISteamUGC_DownloadItem";
const DOWNLOAD_INFO: &CStr = c"SteamAPI_ISteamUGC_GetItemDownloadInfo";
const SUSPEND_DOWNLOADS: &CStr = c"SteamAPI_ISteamUGC_SuspendDownloads";
const RELEASE_THREAD_MEMORY: &CStr = c"SteamAPI_ReleaseCurrentThreadMemory";
/// Accessor of the user interface, at a version the game's own DLL exports.
const USER: &CStr = c"SteamAPI_SteamUser_v021";
const GET_STEAM_ID: &CStr = c"SteamAPI_ISteamUser_GetSteamID";
/// `k_EItemStateSubscribed` in `EItemState`.
pub const SUBSCRIBED: u32 = 1;
/// `k_EItemStateInstalled`.
pub const INSTALLED: u32 = 4;
/// `k_EItemStateDownloading` and `k_EItemStateDownloadPending`.
pub const DOWNLOADING: u32 = 16 | 32;
/// `k_EItemStateNeedsUpdate` or either download bit: a newer version is on its way.
pub const COMING: u32 = 8 | DOWNLOADING;

/// A `SteamAPI_Steam*_vNNN` accessor; returns the interface, or null before Steam is up.
type InterfaceFn = unsafe extern "C" fn() -> *mut c_void;
type GetItemStateFn = unsafe extern "C" fn(ugc: *mut c_void, item: u64) -> u32;
type SubscribedCountFn = unsafe extern "C" fn(ugc: *mut c_void) -> u32;
type DownloadItemFn =
    unsafe extern "C" fn(ugc: *mut c_void, item: u64, high_priority: bool) -> bool;
type DownloadInfoFn =
    unsafe extern "C" fn(ugc: *mut c_void, item: u64, done: *mut u64, total: *mut u64) -> bool;
type SuspendFn = unsafe extern "C" fn(ugc: *mut c_void, suspend: bool);
type ReleaseFn = unsafe extern "C" fn();
/// The flat API returns the `CSteamID` as its 64 bits.
type GetSteamIdFn = unsafe extern "C" fn(user: *mut c_void) -> u64;

// The exports of the game's steam_api64.dll that Retrofit calls.
struct Api {
    ugc: InterfaceFn,
    state: GetItemStateFn,
    download: DownloadItemFn,
    release: ReleaseFn,
}

impl Api {
    fn find() -> Result<Self, String> {
        let dll = loaded()?;
        // SAFETY: each type is that export's signature in Steamworks' steam_api_flat.h and steam_api.h (SDK 1.53,
        // whose UGC interface is version 016).
        unsafe {
            Ok(Self {
                ugc: module::export::<InterfaceFn>(dll, UGC).map_err(missing)?,
                state: module::export::<GetItemStateFn>(dll, GET_ITEM_STATE).map_err(missing)?,
                download: module::export::<DownloadItemFn>(dll, DOWNLOAD_ITEM).map_err(missing)?,
                release: module::export::<ReleaseFn>(dll, RELEASE_THREAD_MEMORY)
                    .map_err(missing)?,
            })
        }
    }

    fn with_interface<T>(&self, call: impl FnOnce(*mut c_void) -> T) -> Option<T> {
        // SAFETY: both pointers are steam_api64.dll's own exports, resolved in `find`.
        unsafe { with_interface(self.ugc, self.release, call) }
    }
}

/// Runs `call` on the interface `accessor` returns, then frees what Steam kept for this thread (the next call
/// allocates it again). `None` while the game has not started Steam.
///
/// # Safety
/// `accessor` is an interface's accessor in steam_api64.dll and `release` its `SteamAPI_ReleaseCurrentThreadMemory`.
unsafe fn with_interface<T>(
    accessor: InterfaceFn,
    release: ReleaseFn,
    call: impl FnOnce(*mut c_void) -> T,
) -> Option<T> {
    // SAFETY: the caller guarantees both pointers; neither function takes arguments.
    let interface = unsafe { accessor() };
    let answer = (!interface.is_null()).then(|| call(interface));
    // SAFETY: as above.
    unsafe { release() };
    answer
}

// The game's steam_api64.dll. The game imports it, so it stays loaded while the game runs.
fn loaded() -> Result<HMODULE, String> {
    module_named(DLL_NAME, DLL_NAME_W)
}

fn module_named(name: &str, wide: PCWSTR) -> Result<HMODULE, String> {
    // SAFETY: a lookup by a NUL-terminated name; it loads nothing.
    let dll = unsafe { GetModuleHandleW(wide) };
    if dll.is_null() {
        Err(format!("{name} is not loaded"))
    } else {
        Ok(dll)
    }
}

/// Checks that the game's steam_api64.dll and the Steam client it loaded carry Valve's signature. Meaningful only
/// once the game has started Steam and the client is loaded.
pub fn genuine() -> Result<(), String> {
    for (name, wide) in [(DLL_NAME, DLL_NAME_W), (CLIENT_NAME, CLIENT_NAME_W)] {
        let module = module_named(name, wide)?;
        let file = layout::module_file(module).ok_or_else(|| format!("{name} has no file"))?;
        signed_by_valve(&file, authenticode::signer(&file))?;
    }
    Ok(())
}

// `signer` is the outcome of checking `file`'s signature.
fn signed_by_valve(file: &Path, signer: Result<String, String>) -> Result<(), String> {
    let signer = signer?;
    if signer == VALVE {
        Ok(())
    } else {
        Err(format!(
            "{} is signed by {signer}, not {VALVE}",
            file.display()
        ))
    }
}

fn missing(name: &CStr) -> String {
    format!("{DLL_NAME} has no {}", name.to_string_lossy())
}

/// The Steam ID of the account the game started Steam with; `None` while it has not.
pub fn local_steam_id() -> Result<Option<u64>, String> {
    let dll = loaded()?;
    // SAFETY: each type is that export's signature in Steamworks' steam_api_flat.h and steam_api.h.
    let (user, steam_id, release) = unsafe {
        (
            module::export::<InterfaceFn>(dll, USER).map_err(missing)?,
            module::export::<GetSteamIdFn>(dll, GET_STEAM_ID).map_err(missing)?,
            module::export::<ReleaseFn>(dll, RELEASE_THREAD_MEMORY).map_err(missing)?,
        )
    };
    // SAFETY: steam_api64.dll's own exports; `steam_id` gets the live interface of its accessor.
    Ok(unsafe { with_interface(user, release, |interface| steam_id(interface)) })
}

/// Steam's `EItemState` bits for the Workshop item `item`; `None` while the game has not started Steam.
pub fn item_state(item: u64) -> Result<Option<u32>, String> {
    let api = Api::find()?;
    // SAFETY: a live interface from its own accessor and a plain item id.
    Ok(api.with_interface(|interface| unsafe { (api.state)(interface, item) }))
}

/// Whether Steam lists any subscription of this account in the game: it has loaded them, so an item it calls not
/// subscribed is not.
pub fn lists_subscriptions() -> bool {
    let (Ok(api), Ok(dll)) = (Api::find(), loaded()) else {
        return false;
    };
    // SAFETY: the export's signature in SDK 1.53's steam_api_flat.h.
    let Ok(count) = (unsafe { module::export::<SubscribedCountFn>(dll, SUBSCRIBED_COUNT) }) else {
        return false;
    };
    // SAFETY: a live interface from its own accessor.
    api.with_interface(|interface| unsafe { count(interface) })
        .is_some_and(|count| count > 0)
}

/// Asks Steam to bring the Workshop item `item` up to date, at normal priority. Refused unless the player is
/// subscribed: for an unsubscribed item Steam would download it all over again.
pub fn request_update(item: u64) -> Result<(), String> {
    let api = Api::find()?;
    api.with_interface(|interface| {
        // SAFETY: a live interface from its own accessor and a plain item id.
        if unsafe { (api.state)(interface, item) } & SUBSCRIBED == 0 {
            Err("the player is not subscribed to it".to_owned())
        // SAFETY: as above; Steam copies what it needs.
        } else if unsafe { (api.download)(interface, item, false) } {
            Ok(())
        } else {
            Err("Steam turned the request down".to_owned())
        }
    })
    .unwrap_or_else(|| Err("Steam gave no Workshop interface".to_owned()))
}

/// Asks Steam for the Workshop item `item`, subscribed or not. Steam downloads it or brings the copy on disk up to
/// date.
pub fn request_download(item: u64) -> Result<(), String> {
    let api = Api::find()?;
    // SAFETY: a live interface from its own accessor and a plain item id.
    match api.with_interface(|interface| unsafe { (api.download)(interface, item, false) }) {
        Some(true) => Ok(()),
        Some(false) => Err("Steam turned the request down".to_owned()),
        None => Err("Steam gave no Workshop interface".to_owned()),
    }
}

/// Total size in bytes of the download of `item` in progress, or 0 if there is none.
pub fn download_bytes(item: u64) -> Result<u64, String> {
    let api = Api::find()?;
    // SAFETY: the export's signature in SDK 1.53's steam_api_flat.h.
    let info =
        unsafe { module::export::<DownloadInfoFn>(loaded()?, DOWNLOAD_INFO) }.map_err(missing)?;
    api.with_interface(|interface| {
        let (mut done, mut total) = (0, 0);
        // SAFETY: a live interface from its own accessor, a plain item id and two u64s to write.
        let known = unsafe { info(interface, item, &raw mut done, &raw mut total) };
        if known { total } else { 0 }
    })
    .ok_or_else(|| "Steam gave no Workshop interface".to_owned())
}

/// Set once `stop_downloads` has stopped them in this run.
static STOPPED: AtomicBool = AtomicBool::new(false);

/// Suspends every Workshop download until the game exits, after which Steam resumes them. Does nothing when Steam
/// is not running.
pub fn stop_downloads() {
    let (Ok(api), Ok(dll)) = (Api::find(), loaded()) else {
        return;
    };
    // SAFETY: the export's signature in SDK 1.53's steam_api_flat.h.
    if let Ok(suspend) = unsafe { module::export::<SuspendFn>(dll, SUSPEND_DOWNLOADS) } {
        // SAFETY: a live interface from its own accessor.
        let suspended = api.with_interface(|interface| unsafe { suspend(interface, true) });
        if suspended.is_some() {
            STOPPED.store(true, Ordering::Relaxed);
        }
    }
}

/// Whether `stop_downloads` stopped the Workshop's downloads in this run.
pub fn downloads_stopped() -> bool {
    STOPPED.load(Ordering::Relaxed)
}

/// Frees what Steam kept for this thread, after calls that went around `Api::with_interface`.
pub fn release_thread_memory() {
    if let Ok(api) = Api::find() {
        // SAFETY: takes nothing; frees only what Steam kept for this thread, which the next call makes again.
        unsafe { (api.release)() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wide_dll_name_is_the_dll_name() {
        let wide: Vec<u16> = (0..)
            // SAFETY: `w!` ends the string with a NUL, and the loop stops there.
            .map(|index| unsafe { *DLL_NAME_W.add(index) })
            .take_while(|&unit| unit != 0)
            .collect();
        assert_eq!(String::from_utf16_lossy(&wide), DLL_NAME);
        let wide: Vec<u16> = (0..)
            // SAFETY: as above.
            .map(|index| unsafe { *CLIENT_NAME_W.add(index) })
            .take_while(|&unit| unit != 0)
            .collect();
        assert_eq!(String::from_utf16_lossy(&wide), CLIENT_NAME);
    }

    #[test]
    fn only_valves_signature_passes() {
        let file = Path::new(r"C:\Steam\steamclient64.dll");
        assert_eq!(signed_by_valve(file, Ok("Valve Corp.".to_owned())), Ok(()));
        assert_eq!(
            signed_by_valve(file, Ok("Goldberg".to_owned())),
            Err(r"C:\Steam\steamclient64.dll is signed by Goldberg, not Valve Corp.".to_owned())
        );
        assert_eq!(
            signed_by_valve(file, Ok("Valve Corp".to_owned())),
            Err(r"C:\Steam\steamclient64.dll is signed by Valve Corp, not Valve Corp.".to_owned())
        );
        assert_eq!(
            signed_by_valve(file, Err("no valid signature".to_owned())),
            Err("no valid signature".to_owned())
        );
    }

    #[test]
    fn a_process_without_steam_is_told_so_and_nothing_is_called() {
        // The test binary never loads steam_api64.dll.
        let not_loaded = "steam_api64.dll is not loaded".to_owned();
        assert_eq!(request_update(7), Err(not_loaded.clone()));
        assert_eq!(request_download(7), Err(not_loaded.clone()));
        assert_eq!(download_bytes(7), Err(not_loaded.clone()));
        stop_downloads();
        assert!(!downloads_stopped());
        release_thread_memory();
        assert_eq!(item_state(7), Err(not_loaded.clone()));
        assert!(!lists_subscriptions());
        assert_eq!(local_steam_id(), Err(not_loaded.clone()));
        assert_eq!(genuine(), Err(not_loaded));
    }
}
