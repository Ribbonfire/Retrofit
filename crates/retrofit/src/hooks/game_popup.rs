//! Calls the game's own OK and YES/NO popups through PopUpManager's single instance. The main menu's notices
//! (`hooks::popup`) and the map editors' explanation of why Play did not start (`hooks::maps::editor_play`) use them.
//!
//! The manager queues each popup and the main loop shows it with the game's look and sounds, whatever state is
//! running, exactly as for the game's own popups. Everything here runs on the main thread only.

use std::ffi::{CStr, c_void};
use std::mem;

use crate::game::build::{OK_POPUP_SLOT, PopupSites, YES_NO_POPUP_SLOT};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::msvc::{MsvcString, PlainFunction};

/// The game's own warning title; the game translates it into the player's language.
const TITLE: &CStr = c"#{ERRMSG_TITLE_WARNING}";

/// "C-unwind" so that a C++ exception from the game is defined behaviour (a `catch_unwind` further up then ends the
/// process).
pub type OkFn = unsafe extern "C-unwind" fn(
    manager: *mut c_void,
    title: *const MsvcString,
    message: *const MsvcString,
    force_dynamic: bool,
    on_ok: *const PlainFunction,
);

/// `on_yes` runs on YES, `on_no` on NO (the game's options pages pass a no-op for it).
pub type YesNoFn = unsafe extern "C-unwind" fn(
    manager: *mut c_void,
    title: *const MsvcString,
    message: *const MsvcString,
    on_yes: *const PlainFunction,
    on_no: *const PlainFunction,
);

/// Absolute addresses of the popup machinery in the loaded exe.
pub struct GamePopup {
    /// `PopUpManager::ms_pInstance`.
    pub instance: usize,
    pub manager_vtable: usize,
    pub ok_popup: usize,
    pub yes_no_popup: Option<usize>,
}

impl GamePopup {
    pub fn at(image: &Image, sites: &PopupSites) -> Result<Self, InstallError> {
        let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
        Ok(Self {
            instance: address(sites.manager_instance_rva)?,
            manager_vtable: address(sites.manager_vtable_rva)?,
            ok_popup: address(sites.ok_popup.rva)?,
            // Optional: if it falls outside the image only questions are lost, never the OK popup.
            yes_no_popup: (sites.yes_no_popup.as_ref()).and_then(|site| image.place(site.rva)),
        })
    }

    /// The manager, once the game has created it.
    ///
    /// # Safety
    /// `instance` is a pointer cell in the loaded exe's .data.
    pub unsafe fn manager(&self) -> Option<*const usize> {
        // SAFETY: the caller's contract; the game writes the cell once, on the main thread, before the menu runs.
        let manager = unsafe { (self.instance as *const *const usize).read_volatile() };
        (!manager.is_null()).then_some(manager)
    }

    /// Returns the game's OK popup, if `manager`'s class and its slot are the ones discovery found.
    ///
    /// # Safety
    /// `manager` is a live object.
    pub unsafe fn of(&self, manager: *const usize) -> Result<OkFn, String> {
        // SAFETY: a live object's first qword, its vtable.
        let vtable = unsafe { manager.read() };
        if vtable != self.manager_vtable {
            return Err(format!(
                "PopUpManager's instance has the vtable {vtable:#x}, not its class's"
            ));
        }
        // SAFETY: the class's vtable, whose slots discovery read.
        let ok = unsafe { (vtable as *const usize).add(OK_POPUP_SLOT as usize).read() };
        if ok != self.ok_popup {
            return Err(format!(
                "PopUpManager's OK popup slot holds {ok:#x}, not the game's (another module hooked it)"
            ));
        }
        // SAFETY: a function whose body discovery matched against the reference build; it has this signature.
        Ok(unsafe { mem::transmute::<usize, OkFn>(ok) })
    }

    /// Returns the game's YES/NO popup, if discovery found it and `manager`'s slot still holds it. `manager` must be
    /// one that `of` accepted.
    ///
    /// # Safety
    /// `manager` is a live object.
    pub unsafe fn yes_no_of(&self, manager: *const usize) -> Option<YesNoFn> {
        let found = self.yes_no_popup?;
        // SAFETY: a live object's first qword, its vtable, whose class `of` checked.
        let vtable = unsafe { manager.read() };
        // SAFETY: the class's vtable, whose slots discovery read.
        let held = unsafe {
            (vtable as *const usize)
                .add(YES_NO_POPUP_SLOT as usize)
                .read()
        };
        // SAFETY: a function whose body discovery matched against the reference build; it has this signature.
        (held == found).then(|| unsafe { mem::transmute::<usize, YesNoFn>(held) })
    }

    /// Queues an OK popup with `message`; pressing OK does nothing else.
    ///
    /// # Safety
    /// On the main thread, with the addresses of the loaded exe.
    pub unsafe fn say(&self, message: &CStr) -> Result<(), String> {
        // SAFETY: the caller's contract.
        let manager = unsafe { self.manager() }.ok_or("the game has no PopUpManager yet")?;
        // SAFETY: the manager lives as long as the game runs (created once, freed at exit).
        let ok = unsafe { self.of(manager) }?;
        // SAFETY: as above.
        unsafe { ask(manager, ok, message, || {}) };
        Ok(())
    }
}

/// Queues the OK popup `ok` with `message` through `manager`; pressing OK calls `then`.
///
/// # Safety
/// `ok` is what `GamePopup::of` returned for `manager`, a live object; called on the main thread.
pub unsafe fn ask(manager: *const usize, ok: OkFn, message: &CStr, then: fn()) {
    let title = MsvcString::over(TITLE);
    let message = MsvcString::over(message);
    // SAFETY: the manager, plus two strings and a function that the call copies before returning, passed as the
    // game's own callers pass them; on the main thread.
    PlainFunction::with(then, |on_ok| unsafe {
        ok(manager.cast_mut().cast(), &title, &message, false, on_ok);
    });
}

/// Queues the YES/NO popup `yes_no` with `message` through `manager`; YES calls `on_yes`, NO calls `on_no`.
///
/// # Safety
/// `yes_no` is what `GamePopup::yes_no_of` returned for `manager`, a live object; called on the main thread.
pub unsafe fn ask_yes_no(
    manager: *const usize,
    yes_no: YesNoFn,
    message: &CStr,
    on_yes: fn(),
    on_no: fn(),
) {
    let title = MsvcString::over(TITLE);
    let message = MsvcString::over(message);
    PlainFunction::with(on_yes, |yes| {
        // SAFETY: the manager, plus two strings and two functions that the call copies before returning, passed as
        // the game's own callers pass them; on the main thread.
        PlainFunction::with(on_no, |no| unsafe {
            yes_no(manager.cast_mut().cast(), &title, &message, yes, no);
        });
    });
}

#[cfg(test)]
pub mod fake;
#[cfg(test)]
mod tests;
