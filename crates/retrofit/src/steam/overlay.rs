//! Tracks whether the Steam overlay is open, from Steam's `GameOverlayActivated_t`.
//!
//! Retrofit registers a callback object the way a game's `STEAM_CALLBACK` does and runs no dispatch of its own: the
//! game's own dispatch of Steam's callbacks delivers it. Layouts follow Steamworks SDK 1.53.

use std::mem::{offset_of, size_of};
use std::sync::atomic::{AtomicBool, Ordering};

use super::{loaded, missing};
use crate::module;

/// `GameOverlayActivated_t::k_iCallback`: `k_iSteamFriendsCallbacks` (300) + 31.
const OVERLAY_ACTIVATED: i32 = 331;

type RegisterFn = unsafe extern "C" fn(*mut Callback, i32);

/// `CCallbackBase` from steam_api_common.h, as MSVC x64 lays it out. Its two `Run` methods are overloads, which MSVC
/// puts in the vtable in reverse order: the call-result one first, then the callback one.
#[repr(C)]
struct Callback {
    vtable: &'static VTable,
    flags: u8,
    id: i32,
}

const _: () = assert!(
    size_of::<Callback>() == 16
        && offset_of!(Callback, flags) == 8
        && offset_of!(Callback, id) == 12
);

#[repr(C)]
struct VTable {
    run_result: unsafe extern "C" fn(*mut Callback, *const u8, bool, u64),
    run: unsafe extern "C" fn(*mut Callback, *const u8),
    size: unsafe extern "C" fn(*mut Callback) -> i32,
}

static VTABLE: VTable = VTable {
    run_result,
    run,
    size,
};
static UP: AtomicBool = AtomicBool::new(false);

/// Whether the overlay is open, as of Steam's last report. Always false before `watch`.
pub fn is_up() -> bool {
    UP.load(Ordering::Relaxed)
}

/// Registers for Steam's overlay notifications from now on. Fails when the callback cannot be registered.
///
/// # Safety
/// Call once, on the thread that dispatches Steam's callbacks (the game's main thread), after the game has started
/// Steam. Retrofit must never be unloaded afterwards.
pub unsafe fn watch() -> Result<(), String> {
    let dll = loaded()?;
    // SAFETY: the export's signature in steam_api_internal.h.
    let register: RegisterFn =
        unsafe { module::export(dll, c"SteamAPI_RegisterCallback") }.map_err(missing)?;
    let callback = Box::leak(Box::new(Callback {
        vtable: &VTABLE,
        flags: 0,
        id: OVERLAY_ACTIVATED,
    }));
    // SAFETY: a callback object in the header's layout, leaked so it lives for the process; the rest is the
    // caller's contract.
    unsafe { register(callback, OVERLAY_ACTIVATED) };
    Ok(())
}

// # Safety
// Steam calls it with a `GameOverlayActivated_t`, whose first byte is `m_bActive`.
unsafe extern "C" fn run(_: *mut Callback, activated: *const u8) {
    if !activated.is_null() {
        // SAFETY: the caller's contract.
        UP.store(unsafe { activated.read() } != 0, Ordering::Relaxed);
    }
}

// The call-result `Run`; Steam never calls it for a plain callback.
unsafe extern "C" fn run_result(_: *mut Callback, _: *const u8, _: bool, _: u64) {}

// `sizeof(GameOverlayActivated_t)` in SDK 1.53.
unsafe extern "C" fn size(_: *mut Callback) -> i32 {
    1
}

#[cfg(test)]
mod tests {
    use std::ffi::c_void;

    use super::*;

    #[test]
    fn the_overlay_is_up_from_its_coming_to_its_going() {
        let mut callback = Callback {
            vtable: &VTABLE,
            flags: 0,
            id: OVERLAY_ACTIVATED,
        };
        // Call through the vtable as Steam does: the object's first pointer, the callback `Run` in slot two.
        // SAFETY: the object above, a slot of its vtable and the byte Steam would pass.
        let mut said = |active: *const u8| unsafe {
            let object = &raw mut callback;
            let slots = object.cast::<*const c_void>().read().cast::<usize>();
            let run = std::mem::transmute::<usize, unsafe extern "C" fn(*mut Callback, *const u8)>(
                slots.add(1).read(),
            );
            run(object, active);
            is_up()
        };
        assert!(said(&1));
        assert!(said(std::ptr::null()), "nothing said");
        assert!(!said(&0));
    }

    #[test]
    fn a_process_without_steam_is_told_so() {
        // SAFETY: no Steam in the test's process, so nothing is registered.
        let why = unsafe { watch() }.expect_err("no Steam");
        assert_eq!(why, "steam_api64.dll is not loaded");
    }
}
