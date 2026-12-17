//! A feature's On/Off row on an options page, built from the game's own class (`OptionsItemOnOff`, the class of
//! Display's "Bright Color Profile"), so it gets the game's layout, font, skin, spacing and click sound. The page owns
//! the row and shows it through the class's refresh, which it calls on every row before the page appears.
//!
//! The row differs from the game's own in two places. Its `std::function`, which the click handler calls instead of
//! writing the game's settings store when it is set, holds our callable (`hooks::msvc::Callback`); that sets the
//! feature and has the feature's own `save` store it in retrofit.ini, or nowhere. Its vtable is a copy of the class's
//! with a refresh that shows the feature's current state instead of reading the store by the row's key. So a click
//! never writes the game's settings or any game file.

pub(crate) mod labels;

use std::ffi::{CStr, c_void};
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use super::class::{self, RowVtable};
use super::{AddFn, MakerFn, Page, Row};
use crate::game::build::{CallbackOffsets, OnOffRowSites, Site};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::msvc::{Callback, CallbackVtable, MsvcString};
use crate::log;

/// How a row reads, sets and saves its feature.
#[derive(Clone, Copy)]
pub(crate) struct Switch {
    pub(crate) row: Row,
    /// The key the constructor stores in the row. The class's refresh would read the settings store by it, but our
    /// refresh replaces that one; the click handler passes a copy to our callable, which ignores it; the destructor
    /// frees it.
    pub(crate) key: &'static CStr,
    pub(crate) label: fn() -> &'static str,
    pub(crate) is_on: fn() -> bool,
    /// Returns false, changing nothing, when the feature cannot be set.
    pub(crate) set: fn(bool) -> bool,
    /// Persists the feature's current state after a click changed it: in the ini at the given path
    /// (`super::save`), or wherever the feature keeps it (the speed-up's world list,
    /// `speed_up::worlds::row_switched`).
    pub(crate) save: fn(&Path),
    /// Set on a read-only row (`Closed`).
    pub(crate) closed: Option<Closed>,
}

/// A row that shows a setting made elsewhere and takes no click, drawn in the game's disabled look
/// (`super::closed`): a joining client's Keep Advanced, which the host sets.
#[derive(Clone, Copy)]
pub(crate) struct Closed {
    /// Whether the value is known yet. The game builds the page once, as the world loads, which can be before the
    /// host has sent it. So the row is there from the start, each refresh shows what is known at that point, and
    /// until the value arrives neither button is selected.
    pub(crate) known: fn() -> bool,
}

/// A feature with an On/Off row. Each feature is its own type because the class's functions receive only the row,
/// so every feature needs its own refresh and callable.
pub(crate) trait Feature: 'static {
    const SWITCH: Switch;

    /// Set once, before the row is added to the page.
    fn maker() -> &'static OnceLock<RowMaker>;
}

// The class's functions, declared "C": a C++ exception thrown inside one cannot unwind through Rust frames and ends
// the process. Only the constructor throws, when the On/Off layout lacks a widget it casts to. The game's own On/Off
// rows (Controls' "Inverted Y Axis") use the same constructor, so such a layout would break the game's options
// without Retrofit too.
type ConstructFn = unsafe extern "C" fn(
    *mut c_void,
    *mut c_void,
    *const MsvcString,
    *const MsvcString,
) -> *mut c_void;
type SetLookFn = unsafe extern "C" fn(*mut c_void, bool);

/// Everything rows are made and run with: the class's functions and offsets at the addresses discovery found, plus
/// Retrofit's switch.
pub(crate) struct RowMaker {
    construct: ConstructFn,
    maker: MakerFn,
    set_look: SetLookFn,
    row_size: usize,
    callback_offsets: CallbackOffsets,
    callable: &'static CallbackVtable<u8>,
    vtable: &'static RowVtable,
    /// The class's `type_info`, which our callable reports as its target's type. It is a stand-in, since the
    /// callable is no C++ type, and no caller of a row's function is known to ask.
    type_info: usize,
    switch: Switch,
    ini: PathBuf,
    /// Whether a row was added this session, so only the first one is logged.
    added: AtomicBool,
    /// A read-only row's latest instance and its slot, as addresses. Only the page's thread uses them, and only
    /// while the page lives.
    closed_row: Mutex<(usize, usize)>,
}

/// The callable's functions. The click handler passes `on` as a `bool` by pointer.
fn callable<F: Feature>() -> &'static CallbackVtable<u8> {
    const {
        &CallbackVtable {
            copy: Callback::place,
            move_to: Callback::place_moved,
            call: clicked::<F>,
            target_type: target_type::<F>,
            delete_this: Callback::keep,
            get: Callback::get,
        }
    }
}

/// Adds the feature's row to its page through `add_row`, the page's own (`gameplay::add_row`,
/// `gameplay::client::add_row`, `display::add_row`). A click that changes the feature passes `ini` to its `save`.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`.
pub(crate) unsafe fn install<F: Feature>(
    image: &Image,
    sites: &OnOffRowSites,
    ini: PathBuf,
    add_row: impl FnOnce(Row, AddFn) -> Result<(), String>,
) -> Result<(), InstallError> {
    let address = |site: &Site| image.place(site.rva).ok_or(InstallError::OutsideImage);
    let callback_offsets = shape_of_callback(sites.callback_offsets(), sites.row_size())?;
    let (vtable, type_info) = class::vtable_copy(image, sites.on_off_vtable_rva, refresh::<F>)?;
    // SAFETY: each address is the game function discovery matched against the reference body, of the type named.
    let maker = unsafe {
        RowMaker {
            construct: mem::transmute::<usize, ConstructFn>(address(&sites.constructor)?),
            maker: mem::transmute::<usize, MakerFn>(address(&sites.maker)?),
            set_look: mem::transmute::<usize, SetLookFn>(address(&sites.set_look)?),
            row_size: sites
                .row_size()
                .ok_or(InstallError::Shape("the row's size"))?,
            callback_offsets,
            callable: callable::<F>(),
            vtable,
            type_info,
            switch: F::SWITCH,
            ini,
            added: AtomicBool::new(false),
            closed_row: Mutex::new((0, 0)),
        }
    };
    F::maker()
        .set(maker)
        .map_err(|_| InstallError::AlreadyInstalled)?;
    add_row(F::SWITCH.row, add::<F>).map_err(InstallError::Place)
}

/// The row's `std::function`, checked to be aligned for our callable and to lie inside the row.
fn shape_of_callback(
    callback: Option<CallbackOffsets>,
    size: Option<usize>,
) -> Result<CallbackOffsets, InstallError> {
    let (Some(callback), Some(size)) = (callback, size) else {
        return Err(InstallError::Shape("the row's std::function"));
    };
    class::holds_our_callable(callback, size)
        .then_some(callback)
        .ok_or(InstallError::Shape(
            "the row's std::function does not fit the row",
        ))
}

fn maker<F: Feature>() -> &'static RowMaker {
    // The add, the refresh and the callable can only run after the maker is set.
    F::maker().get().unwrap_or_else(|| std::process::abort())
}

// The row's add (`super::AddFn`).
//
// # Safety
// As for `super::AddFn`.
unsafe fn add<F: Feature>(page: &Page, rows: *mut c_void) {
    // SAFETY: the caller's contract.
    unsafe { maker::<F>().add_logged(page, rows) }
}

// The class's refresh, which the page calls through the row's vtable.
unsafe extern "C" fn refresh<F: Feature>(row: *mut c_void) {
    // SAFETY: a row made by `add`, on the page's thread.
    unsafe { maker::<F>().show(row) }
}

// `_Do_call(key, on)`, called by the click handler; `on` is true for the row's On button.
unsafe extern "C" fn clicked<F: Feature>(
    callback: *mut Callback<u8>,
    _key: *mut MsvcString,
    on: *mut u8,
) {
    // SAFETY: the click handler's arguments: our callable, and the bool it passes by reference.
    let (row, on) = unsafe { ((*callback).row, *on != 0) };
    // SAFETY: the row the callable lives in, on the page's thread.
    unsafe { maker::<F>().click(row, on) }
}

impl RowMaker {
    /// Adds the row to `page`, whose rows are `rows`. Logs the session's first row, or why a row was left out.
    ///
    /// # Safety
    /// As for `add`.
    unsafe fn add_logged(&self, page: &Page, rows: *mut c_void) {
        let name = self.switch.row.name();
        // SAFETY: the caller's contract.
        match unsafe { self.add(page, rows) } {
            Ok(label) => {
                if !self.added.swap(true, Ordering::Relaxed) {
                    log::line(&format!(
                        "{name}: the row \"{label}\" stands on the {}",
                        self.switch.row.page()
                    ));
                }
            }
            Err(why) => log::line(&format!(
                "{name}: no row on the {} this time, {why}",
                self.switch.row.page()
            )),
        }
    }

    /// Adds the row to `page`, whose rows are `rows`, and returns the label it was made with.
    ///
    /// # Safety
    /// As for `super::AddFn`, and the class's functions and offsets are the game's (`install`).
    unsafe fn add(&self, page: &Page, rows: *mut c_void) -> Result<&'static str, &'static str> {
        if self.switch.closed.is_some() {
            *self
                .closed_row
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = (0, 0);
        }
        // Everything of ours that can fail goes first: once the page has handed out a slot, a row must fill it.
        let label = (self.switch.label)();
        let caption_text = [label.as_bytes(), b"\0"].concat();
        let caption =
            CStr::from_bytes_with_nul(&caption_text).map_err(|_| "the label holds a NUL")?;
        let key = MsvcString::over(self.switch.key);
        let caption = MsvcString::over(caption);
        // SAFETY: the caller's contract. If the allocator fails, the slot stays empty; the game frees slots only
        // together with their page.
        let (slot, row) = unsafe { (page.slot(rows)?, page.alloc(self.row_size)?) };
        // SAFETY: memory of the class's size, the slot, and two strings the constructor copies. The constructed row's
        // function is left empty by the constructor and has room for our callable (`shape_of_callback`).
        unsafe {
            (self.construct)(row, slot, &caption, &key);
            class::adopt(row, self.callback_offsets, self.callable, self.vtable);
        }
        // SAFETY: the constructed row of the maker's class, on the page's thread.
        unsafe { page.own(rows, row, self.maker) };
        if self.switch.closed.is_some() {
            *self
                .closed_row
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = (row as usize, slot as usize);
        }
        Ok(label)
    }

    /// Shows the feature's current state on `row`.
    ///
    /// # Safety
    /// `row` is a row made by `add`, on the page's thread.
    unsafe fn show(&self, row: *mut c_void) {
        let on = (self.switch.is_on)();
        // SAFETY: the caller's contract.
        unsafe { (self.set_look)(row, on) };
        if let Some(closed) = self.switch.closed {
            let (closed_row, slot) = *self
                .closed_row
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if closed_row == row as usize {
                // SAFETY: the slot the row was made in, which lives as long as the row, on the page's thread.
                unsafe {
                    super::closed::on_off(slot as *mut c_void, (closed.known)().then_some(on))
                };
            }
        }
    }

    /// A click on `row`'s On (`on`) or Off button: sets the feature, shows it on the row, and saves a change. The
    /// click handler sets no look after the call, so this does.
    ///
    /// # Safety
    /// As for `show`.
    unsafe fn click(&self, row: *mut c_void, on: bool) {
        let changed = (self.switch.is_on)() != on && (self.switch.set)(on);
        // SAFETY: the caller's contract.
        unsafe { self.show(row) };
        if changed {
            (self.switch.save)(&self.ini);
        }
    }
}

// `_Target_type()`: returns the stand-in `RowMaker::type_info`.
unsafe extern "C" fn target_type<F: Feature>(_callback: *const Callback<u8>) -> *const c_void {
    maker::<F>().type_info as *const c_void
}

#[cfg(test)]
mod tests;
