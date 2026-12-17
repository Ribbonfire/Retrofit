//! The readout's row on the Display page, below the game's own rows. It lives there rather than on the Gameplay page
//! because every player has the Display page, while a joining client has a Gameplay page only through
//! `option_rows::gameplay::client`, which installs on its own and may be missing.
//!
//! It is a dropdown row of the game's own class (`OptionsItemDropDown`, the class of the Physics Quality row; see
//! `hooks::option_rows`) with the items Off, Simple and Detailed, so it has the game's layout, font and skin and opens
//! and responds to clicks like the game's dropdowns. The page owns it.
//!
//! It differs from the game's rows in two ways. Its `std::function`, which the dropdown calls with the item's value on
//! a click, holds our callable, which sets the readout mode and saves it to retrofit.ini; a click never writes the
//! game's settings or any game file. And its vtable is a copy of the class's with a refresh, called by the page on
//! every row before it shows, that selects the item for the current mode.
//!
//! The dropdown may also call the row's function by itself, with the first item's value: selecting a caption that
//! matches no item clicks item 0 (a refresh with captions the row was not built with would do it). Adding the first
//! item clicks too, though the game's handler stops that because the caption shown is already that item's. Both happen
//! while our code is inside addItem or select, so they are not treated as clicks.

use std::ffi::{CStr, c_void};
use std::mem;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use super::labels::{self, Captions};
use crate::config::{self, Readout};
use crate::game::build::{
    DROPDOWN_CALLBACK, DROPDOWN_ROW_SIZE, FittedPageSites, HOLDER_SIZE, HOLDER_VALUE_OFFSET,
    ReadoutRowSites, Site,
};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::msvc::{Callback, CallbackVtable, EmptyFunction, MsvcString};
use crate::hooks::option_rows::class::{self, DropdownConstructFn, RowVtable};
use crate::hooks::option_rows::{self, MakerFn, Page, Row, display};
use crate::log;
use crate::module::Pinned;

/// The key the constructor stores in the row. The dropdown passes a copy to our callable, which ignores it, and
/// nothing looks the game's settings up by it.
const KEY: &CStr = c"RetrofitPerformanceReadout";

/// The modes in the order of the row's items; an item's value is its index.
const ITEMS: [Readout; 3] = [Readout::Off, Readout::Simple, Readout::Detailed];

// The row's std::function holds our callable, aligned, inside the row; a Holder keeps its value after its vptr.
const _: () = assert!(class::holds_our_callable(
    DROPDOWN_CALLBACK,
    DROPDOWN_ROW_SIZE
));
const _: () = assert!(
    size_of::<usize>() <= HOLDER_VALUE_OFFSET
        && HOLDER_VALUE_OFFSET + size_of::<i32>() <= HOLDER_SIZE
);

// The class's functions are declared "C": a C++ exception thrown inside one cannot pass through Rust frames and aborts
// the process. The constructor (`class::DropdownConstructFn`) and addItem throw on a broken dropdown layout, which the
// game's own dropdown rows (Physics Quality, Display's) load as well, so such a layout breaks the game's options even
// without Retrofit.
/// `addItem(row, &caption, value, &additional, &font)`; `value` is an Any passed by value, which addItem destroys.
type AddItemFn = unsafe extern "C" fn(
    *mut c_void,
    *const MsvcString,
    *mut Any,
    *const MsvcString,
    *const MsvcString,
);
type SelectFn = unsafe extern "C" fn(*mut c_void, *const MsvcString);

/// `MyGUI::Any`: a pointer to its content, here a `Holder<PhysicsQuality>` whose value is an item's index.
#[repr(C)]
struct Any {
    content: *mut c_void,
}

/// Everything needed to make and run rows: the class's functions at the addresses discovery found, plus Retrofit's
/// side, the captions and the mode.
struct RowMaker {
    construct: DropdownConstructFn,
    maker: MakerFn,
    add_item: AddItemFn,
    select: SelectFn,
    vtable: &'static RowVtable,
    /// The class's `type_info`, reported as our callable's target type. It is a stand-in, since the callable is not a
    /// C++ type, for a query no known caller of a row's function makes.
    type_info: usize,
    /// `Holder<PhysicsQuality>`'s vtable, which the content of each of the row's items has.
    holder_vtable: usize,
    captions: fn() -> &'static Captions,
    mode: Mode,
    ini: PathBuf,
    /// Whether a row was added this session, so only the first is logged.
    added: AtomicBool,
    /// The captions the last row was built with, which its refresh selects by: a caption with no matching item would
    /// select the first item.
    built: Mutex<Option<&'static Captions>>,
    /// Set while our code is inside addItem or select; the dropdown's calls of the row's function then are not clicks.
    inside: AtomicBool,
}

/// How the row reads, sets and saves the mode.
#[derive(Clone, Copy)]
struct Mode {
    get: fn() -> Readout,
    set: fn(Readout),
    save: fn(&Path),
}

const MODE: Mode = Mode {
    get: super::mode,
    set: super::set_mode,
    save,
};

// Set once, before the row is added to the page.
static MAKER: OnceLock<RowMaker> = OnceLock::new();

/// The callable's functions; the dropdown passes the clicked item's value, an Any, by pointer.
static CALLBACK_VTABLE: CallbackVtable<Any> = CallbackVtable {
    copy: Callback::place,
    move_to: Callback::place_moved,
    call: chosen,
    target_type,
    delete_this: Callback::keep,
    get: Callback::get,
};

/// Adds the row to the Display page described by `page`. A click on the row saves the mode to `ini`.
///
/// # Safety
/// As for `display::add_row`, with `sites` found in the same exe.
pub unsafe fn install(
    pinned: &Pinned,
    image: &Image,
    page: &FittedPageSites,
    sites: &ReadoutRowSites,
    ini: PathBuf,
) -> Result<(), InstallError> {
    let address = |rva: u32| image.place(rva).ok_or(InstallError::OutsideImage);
    let function = |site: &Site| address(site.rva);
    let (vtable, type_info) = class::vtable_copy(image, sites.dropdown_vtable_rva, refresh)?;
    // SAFETY: each address is the game function discovery found by its reference body, with the type named.
    let maker = unsafe {
        RowMaker {
            construct: mem::transmute::<usize, DropdownConstructFn>(function(&sites.constructor)?),
            maker: mem::transmute::<usize, MakerFn>(function(&sites.maker)?),
            add_item: mem::transmute::<usize, AddItemFn>(function(&sites.add_item)?),
            select: mem::transmute::<usize, SelectFn>(function(&sites.select)?),
            vtable,
            type_info,
            holder_vtable: address(sites.holder_vtable_rva)?,
            captions: labels::current,
            mode: MODE,
            ini,
            added: AtomicBool::new(false),
            built: Mutex::new(None),
            inside: AtomicBool::new(false),
        }
    };
    MAKER
        .set(maker)
        .map_err(|_| InstallError::AlreadyInstalled)?;
    // SAFETY: the caller's contract.
    unsafe { display::add_row(pinned, image, page, Row::Readout, add) }.map_err(InstallError::Place)
}

fn maker() -> &'static RowMaker {
    // The add, the refresh and the callable run only after MAKER is set.
    MAKER.get().unwrap_or_else(|| std::process::abort())
}

// The row's add (`option_rows::AddFn`).
//
// # Safety
// As for `option_rows::AddFn`.
unsafe fn add(page: &Page, rows: *mut c_void) {
    // SAFETY: the caller's contract.
    unsafe { maker().add_logged(page, rows) }
}

// The class's refresh, which the page calls through the row's vtable.
unsafe extern "C" fn refresh(row: *mut c_void) {
    // SAFETY: a row made by `add`, on the page's thread.
    unsafe { maker().show(row) }
}

// `_Do_call(key, value)`, called by the dropdown with the chosen item's value. The game's code is below this frame and
// a panic through it would abort the process, so a panic only loses the click.
unsafe extern "C" fn chosen(_callback: *mut Callback<Any>, _key: *mut MsvcString, value: *mut Any) {
    let maker = maker();
    // SAFETY: the dropdown's argument, a live Any it owns.
    let _ = panic::catch_unwind(AssertUnwindSafe(|| unsafe { maker.choose(value) }));
}

impl RowMaker {
    /// Adds the row to `page`, whose row list is `rows`, and logs the session's first row or why a row was left out.
    ///
    /// # Safety
    /// As for `add`.
    unsafe fn add_logged(&self, page: &Page, rows: *mut c_void) {
        // SAFETY: the caller's contract.
        match unsafe { self.add(page, rows) } {
            Ok(label) => {
                if !self.added.swap(true, Ordering::Relaxed) {
                    log::line(&format!(
                        "performance readout: the row \"{}\" stands on the Display page",
                        label.to_string_lossy()
                    ));
                }
            }
            Err(why) => log::line(&format!(
                "performance readout: no row on the Display page this time, {why}"
            )),
        }
    }

    /// Adds the row to `page`, whose row list is `rows`, the way the page's build adds Physics Quality: constructed,
    /// handed to the page, then filled with its items. Returns the label it was made with.
    ///
    /// # Safety
    /// As for `option_rows::AddFn`, and the class's functions are the game's (`install`).
    unsafe fn add(&self, page: &Page, rows: *mut c_void) -> Result<&'static CStr, &'static str> {
        // Everything that can fail comes first: once the page hands out a slot, the row has to follow. Holders made
        // before a failure leak, 16 bytes each, on a path neither MSVC's allocator (which throws rather than return
        // null) nor the page's own code is known to take.
        let captions = (self.captions)();
        let mut holders = [ptr::null_mut(); ITEMS.len()];
        for (index, holder) in holders.iter_mut().enumerate() {
            // SAFETY: the caller's contract.
            *holder = unsafe { self.holder(page, index) }?;
        }
        // SAFETY: the caller's contract. If the allocator returns null the slot stays empty; the game frees a slot
        // only with its page.
        let (slot, row) = unsafe { (page.slot(rows)?, page.alloc(DROPDOWN_ROW_SIZE)?) };
        let (label, key) = (MsvcString::over(captions.label), MsvcString::over(KEY));
        // SAFETY: memory of the class's size, the slot, two strings and an empty function the constructor copies; then
        // the constructed row, whose function the constructor leaves empty and which has room for our callable (the
        // assertion above); then a row of the maker's class, on the page's thread.
        unsafe {
            (self.construct)(row, slot, &label, &key, &EmptyFunction::new());
            class::adopt(row, DROPDOWN_CALLBACK, &CALLBACK_VTABLE, self.vtable);
            page.own(rows, row, self.maker);
        }
        *self.built.lock().unwrap_or_else(PoisonError::into_inner) = Some(captions);
        let none = MsvcString::over(c"");
        self.inside(|| {
            for (caption, content) in captions.items.into_iter().zip(holders) {
                let caption = MsvcString::over(caption);
                let mut value = Any { content };
                // SAFETY: the row the page now owns, alive while the page builds; addItem copies the strings, and
                // clones and frees the Any's content, so the holder is not touched after the call.
                unsafe { (self.add_item)(row, &caption, &mut value, &none, &none) };
            }
        });
        Ok(captions.label)
    }

    /// The content of the item at `index`: a `Holder<PhysicsQuality>` holding the index, allocated with the game's
    /// allocator, which the Holder's destructor frees.
    ///
    /// # Safety
    /// On the thread building the page.
    unsafe fn holder(&self, page: &Page, index: usize) -> Result<*mut c_void, &'static str> {
        // SAFETY: the caller's contract.
        let holder = unsafe { page.alloc(HOLDER_SIZE) }?;
        // SAFETY: memory of the Holder's size; its vptr and value lie inside it (the assertion above).
        unsafe {
            holder.cast::<usize>().write(self.holder_vtable);
            holder
                .byte_add(HOLDER_VALUE_OFFSET)
                .cast::<i32>()
                .write(index as i32);
        }
        Ok(holder)
    }

    /// Selects the item for the current mode on `row`.
    ///
    /// # Safety
    /// `row` is a row made by `add`, on the page's thread.
    unsafe fn show(&self, row: *mut c_void) {
        let built = *self.built.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(captions) = built else {
            return;
        };
        let caption = MsvcString::over(captions.items[item_of((self.mode.get)())]);
        // SAFETY: the caller's contract; select copies the caption.
        self.inside(|| unsafe { (self.select)(row, &caption) });
    }

    /// Handles a click on the item whose value is `value`: the readout uses its mode from the next frame on, and a
    /// change is saved. The dropdown already shows the item.
    ///
    /// # Safety
    /// `value` is a live Any.
    unsafe fn choose(&self, value: *const Any) {
        if self.inside.load(Ordering::Relaxed) {
            return;
        }
        // SAFETY: the caller's contract.
        let Some(mode) = (unsafe { self.mode_in(value) }) else {
            return;
        };
        if mode != (self.mode.get)() {
            (self.mode.set)(mode);
            (self.mode.save)(&self.ini);
        }
    }

    /// The mode of the item whose value is `value`; `None` for an Any with no content or content of another type,
    /// which none of our items hold.
    ///
    /// # Safety
    /// As for `choose`.
    unsafe fn mode_in(&self, value: *const Any) -> Option<Readout> {
        // SAFETY: the caller's contract.
        let content = unsafe { (*value).content };
        // SAFETY: a live Any's content is a live Holder whose first qword is its vptr; one with our Holder's vptr
        // keeps the value after it.
        let index = unsafe {
            if content.is_null() || content.cast::<usize>().read() != self.holder_vtable {
                return None;
            }
            content.byte_add(HOLDER_VALUE_OFFSET).cast::<i32>().read()
        };
        usize::try_from(index)
            .ok()
            .and_then(|index| ITEMS.get(index).copied())
    }

    /// Runs `call` with `inside` set, so the dropdown's own calls of the row's function during it are ignored.
    /// Afterwards `inside` is restored even if `call` unwinds: a nested call keeps the outer value, and a panic caught
    /// further up cannot leave every click ignored.
    fn inside(&self, call: impl FnOnce()) {
        struct Restore<'a> {
            flag: &'a AtomicBool,
            was: bool,
        }
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.flag.store(self.was, Ordering::Relaxed);
            }
        }
        let _restore = Restore {
            flag: &self.inside,
            was: self.inside.swap(true, Ordering::Relaxed),
        };
        call();
    }
}

/// The index of `mode`'s item.
fn item_of(mode: Readout) -> usize {
    match mode {
        Readout::Off => 0,
        Readout::Simple => 1,
        Readout::Detailed => 2,
    }
}

// `_Target_type()`: returns the stand-in `RowMaker::type_info`.
unsafe extern "C" fn target_type(_callback: *const Callback<Any>) -> *const c_void {
    maker().type_info as *const c_void
}

/// Saves the mode current when the save runs to `ini` (`option_rows::save`).
fn save(ini: &Path) {
    let ini = ini.to_path_buf();
    option_rows::save(Row::Readout, move || {
        let mode = super::mode();
        option_rows::saved_line(
            Row::Readout,
            mode.name(),
            config::store_performance_readout(&ini, mode),
        )
    });
}

#[cfg(test)]
mod tests;
