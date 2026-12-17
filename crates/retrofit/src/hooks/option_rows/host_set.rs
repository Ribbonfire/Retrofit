//! The rows on a joining client's Gameplay page for settings the host makes. Physics Quality and Multiplayer show what
//! is in effect in the game and do not open. Physics Quality is our own dropdown row, of the game's class
//! (`OptionsItemDropDown`) under the game's label, showing the levels this game's worlds run at as the readout reads
//! them (`readout::last_levels_said`). Multiplayer is the game's own row. Its value would be the client's own setting,
//! which only matters when the client hosts, so it reads "Set by host" in the game's language instead. Both rows are
//! closed (`closed`): the game's disabled look, and no mouse input.
//!
//! Our row's refresh fills in both. The page calls it before showing, after the build has made every row, and the
//! class's own refresh does nothing, so no game code writes the values back.

use std::ffi::{CStr, CString, c_void};
use std::mem;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use super::class::{self, DropdownConstructFn, RowVtable};
use super::{MakerFn, Page};
use crate::game::build::{DROPDOWN_CALLBACK, DROPDOWN_ROW_SIZE, MyGuiSites, ReadoutRowSites};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::msvc::{Callback, CallbackVtable, EmptyFunction, MsvcString};
use crate::hooks::mygui::MyGuiCalls;
use crate::hooks::readout;
use crate::language;
use crate::log;

/// The game's label of its Physics Quality row.
const LABEL: &CStr = c"#{MENU_OPTIONS_GAMEPLAY_PHYSICS_QUALITY}";
/// The key the constructor stores in the row. Nothing reads the game's settings store by it.
const KEY: &CStr = c"RetrofitHostPhysicsQuality";
/// The row's value before any world step has reported a level.
const NO_LEVEL: &CStr = c"-";

/// The collapsed dropdown's value (`DropDown_Options_Collapsed.layout`).
const VALUE_NAME: &CStr = c"SelectedValue";

const SET_BY_HOST: &CStr = c"Set by host";

/// "Set by host" for each of the game's language folders, using the game's own word for the host in that language
/// (`ERRMSG_SERVER_SHUTDOWN_LINE1`).
static SET_BY_HOST_IN: [(&str, &CStr); 10] = [
    ("Brazilian", c"Definido pelo anfitrião"),
    ("Chinese", c"由房主设置"),
    ("French", c"Défini par l’hôte"),
    ("German", c"Vom Host festgelegt"),
    ("Italian", c"Impostato dall’host"),
    ("Japanese", c"ホストが設定"),
    ("Korean", c"호스트가 설정"),
    ("Polish", c"Ustawia gospodarz"),
    ("Russian", c"Задаёт хост"),
    ("Spanish", c"Definido por el anfitrión"),
];

// The row's std::function has room for our callable, aligned, inside the row.
const _: () = assert!(class::holds_our_callable(
    DROPDOWN_CALLBACK,
    DROPDOWN_ROW_SIZE
));

struct HostSet {
    construct: DropdownConstructFn,
    maker: MakerFn,
    vtable: &'static RowVtable,
    /// The class's `type_info`, our callable's stand-in target type (explained in `readout::row`).
    type_info: usize,
    mygui: MyGuiCalls,
    /// The rows of the page built last: our row, its slot, and the Multiplayer row's slot.
    built: Mutex<Built>,
    /// Whether a missing widget was logged; it is logged once per run.
    missing_said: AtomicBool,
}

/// The page's rows, as addresses that only the page's thread uses and only while the page lives, and the text for its
/// Multiplayer row.
#[derive(Clone, Copy, Default)]
struct Built {
    row: usize,
    slot: usize,
    multiplayer: usize,
    set_by_host: &'static CStr,
}

static HOST_SET: OnceLock<HostSet> = OnceLock::new();

/// The callable in our row's `std::function`. Nothing calls it: the row has no items and never opens.
static CALLBACK_VTABLE: CallbackVtable<c_void> = CallbackVtable {
    copy: Callback::place,
    move_to: Callback::place_moved,
    call: ignored,
    target_type,
    delete_this: Callback::keep,
    get: Callback::get,
};

/// Prepares the rows with the dropdown class's functions at `row_sites` and MyGUI's at `mygui_sites`.
///
/// # Safety
/// `image` is the loaded exe in which discovery found both.
pub(crate) unsafe fn install(
    image: &Image,
    row_sites: &ReadoutRowSites,
    mygui_sites: &MyGuiSites,
) -> Result<(), InstallError> {
    let address = |rva: u32| image.place(rva).ok_or(InstallError::OutsideImage);
    let (vtable, type_info) = class::vtable_copy(image, row_sites.dropdown_vtable_rva, refresh)?;
    // SAFETY: the caller's contract.
    let mygui = unsafe { MyGuiCalls::at(image, mygui_sites) }.ok_or(InstallError::OutsideImage)?;
    // SAFETY: each address is the game function discovery matched against the reference body, of the type named.
    let host_set = unsafe {
        HostSet {
            construct: mem::transmute::<usize, DropdownConstructFn>(address(
                row_sites.constructor.rva,
            )?),
            maker: mem::transmute::<usize, MakerFn>(address(row_sites.maker.rva)?),
            vtable,
            type_info,
            mygui,
            built: Mutex::new(Built::default()),
            missing_said: AtomicBool::new(false),
        }
    };
    HOST_SET
        .set(host_set)
        .map_err(|_| InstallError::AlreadyInstalled)
}

fn host_set() -> &'static HostSet {
    // The add and the refresh can only run after HOST_SET is set.
    HOST_SET.get().unwrap_or_else(|| std::process::abort())
}

/// Adds our Physics Quality row (`option_rows::AddFn`).
///
/// # Safety
/// As for `option_rows::AddFn`.
pub(crate) unsafe fn add(page: &Page, rows: *mut c_void) {
    // SAFETY: the caller's contract.
    if let Err(why) = unsafe { host_set().add(page, rows) } {
        log::line(&format!(
            "client page: no Physics Quality row this time, {why}"
        ));
    }
}

/// Records `slot`, the game's Multiplayer row's slot on the page being built, for our row's refresh.
pub(crate) fn multiplayer_slot(slot: *mut c_void) {
    let Some(host_set) = HOST_SET.get() else {
        return;
    };
    host_set
        .built
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .multiplayer = slot as usize;
}

// The class's refresh, which the page calls through the row's vtable.
unsafe extern "C" fn refresh(row: *mut c_void) {
    // SAFETY: a row made by `add`, on the page's thread.
    unsafe { host_set().fill(row) }
}

unsafe extern "C" fn ignored(
    _callback: *mut Callback<c_void>,
    _key: *mut MsvcString,
    _value: *mut c_void,
) {
}

// `_Target_type()`: returns the stand-in `HostSet::type_info`.
unsafe extern "C" fn target_type(_callback: *const Callback<c_void>) -> *const c_void {
    host_set().type_info as *const c_void
}

impl HostSet {
    /// Adds our row to `page`, whose rows are `rows`, the way the page's build adds its Physics Quality row, but with
    /// no items.
    ///
    /// # Safety
    /// As for `option_rows::AddFn`, and the class's functions are the game's (`install`).
    unsafe fn add(&self, page: &Page, rows: *mut c_void) -> Result<(), &'static str> {
        // Cleared first, so that if this row fails, the Multiplayer slot is not paired with a row of an earlier page.
        *self.built.lock().unwrap_or_else(PoisonError::into_inner) = Built::default();
        // SAFETY: the caller's contract. If the allocator fails, the slot stays empty; the game frees slots only
        // together with their page.
        let (slot, row) = unsafe { (page.slot(rows)?, page.alloc(DROPDOWN_ROW_SIZE)?) };
        let (label, key) = (MsvcString::over(LABEL), MsvcString::over(KEY));
        // SAFETY: memory of the class's size, the slot, and two strings and an empty function the constructor copies.
        // The constructor leaves the row's function empty, and it has room for our callable (the assertion above).
        // Then the row is of the maker's class, on the page's thread.
        unsafe {
            (self.construct)(row, slot, &label, &key, &EmptyFunction::new());
            class::adopt(row, DROPDOWN_CALLBACK, &CALLBACK_VTABLE, self.vtable);
            page.own(rows, row, self.maker);
        }
        *self.built.lock().unwrap_or_else(PoisonError::into_inner) = Built {
            row: row as usize,
            slot: slot as usize,
            multiplayer: 0,
            set_by_host: set_by_host_in(language::saved().as_deref()),
        };
        Ok(())
    }

    /// Writes the running levels into our row and "Set by host" into the Multiplayer row, and closes both.
    ///
    /// # Safety
    /// `row` is a row made by `add`, on the page's thread.
    unsafe fn fill(&self, row: *mut c_void) {
        let built = *self.built.lock().unwrap_or_else(PoisonError::into_inner);
        if built.row != row as usize {
            return;
        }
        let levels = readout::last_levels_said().and_then(|said| CString::new(said).ok());
        let levels = levels.as_deref().unwrap_or(NO_LEVEL);
        // SAFETY: the slots of the page that owns `row`, which is alive while the page calls its refresh.
        unsafe {
            self.show(built.slot as *mut c_void, levels);
            if built.multiplayer != 0 {
                self.show(built.multiplayer as *mut c_void, built.set_by_host);
            }
        }
    }

    /// Writes `value` into the dropdown under `slot` and closes it. Logs a widget it cannot find.
    ///
    /// # Safety
    /// `slot` is a live row's slot, on the main thread.
    unsafe fn show(&self, slot: *mut c_void, value: &CStr) {
        // SAFETY: the caller's contract.
        let missing = match unsafe { self.mygui.find_text_box(slot, VALUE_NAME) } {
            Ok(Some(text)) => {
                // SAFETY: a TextBox under the live slot.
                unsafe { self.mygui.write(text, value) };
                None
            }
            Ok(None) => Some("it has no value's text".to_owned()),
            Err(why) => Some(why),
        };
        if let Some(why) = missing
            && !self.missing_said.swap(true, Ordering::Relaxed)
        {
            log::line(&format!("client page: a row's value is not written, {why}"));
        }
        // SAFETY: the caller's contract.
        unsafe { super::closed::dropdown(slot) };
    }
}

/// "Set by host" in `language`, falling back to English.
fn set_by_host_in(language: Option<&str>) -> &'static CStr {
    language::pick(&SET_BY_HOST_IN, language)
        .copied()
        .unwrap_or(SET_BY_HOST)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_by_host_is_said_in_each_of_the_games_languages() {
        for folder in language::FOLDERS {
            let said = set_by_host_in(Some(folder));
            assert_eq!(said == SET_BY_HOST, folder == "English", "{folder}");
            assert!(
                !said.to_bytes().contains(&b'#'),
                "{folder}: MyGUI reads # as a tag"
            );
        }
        assert_eq!(set_by_host_in(None), SET_BY_HOST);
        assert_eq!(set_by_host_in(Some("Klingon")), SET_BY_HOST);
    }
}
