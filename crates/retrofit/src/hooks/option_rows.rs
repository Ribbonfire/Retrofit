//! Retrofit's rows on the game's options pages, built with the game's own functions while the game builds the page: the
//! physics level and the speed-up on the Gameplay page (`gameplay`), the rows a joining client sees for the host's
//! settings (`host_set`), and the performance readout and community skins on the Display page (`display`). The switches
//! in the MODS panel save through `save` as well.
//!
//! A row is added the same way the page adds its own (`Page`): a slot from the page's stack, the row from the game's
//! allocator and its class's constructor, then a shared pointer from the class's maker, pushed into the page's rows.
//! From then on the page owns the row and destroys it along with itself, through the class's virtual destructor.
//!
//! Clicking a row sets its feature and saves it to retrofit.ini off the page's thread. All rows share one save lock,
//! so two saves of the file never interleave.

pub(crate) mod class;
pub(crate) mod closed;
pub(crate) mod display;
mod fitted;
pub(crate) mod gameplay;
pub(crate) mod host_set;
pub(crate) mod on_off;

use std::ffi::c_void;
use std::fmt;
use std::io;
use std::mem;
use std::panic::{self, AssertUnwindSafe};
use std::ptr;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread;

use crate::config;
use crate::features::Part;
use crate::game::build::{RowFunctionSites, Site};
use crate::game::image::Image;
use crate::log;
use crate::patch::call::RetargetError;

// The game's functions, declared "C". Only the allocator (`operator new`) can throw, with `bad_alloc` when memory runs
// out; that unwinds through these frames and ends the process, as it would end the game.
pub(crate) type PushFn = unsafe extern "C" fn(*mut c_void, *const SharedPtr);
pub(crate) type StackAddFn = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
pub(crate) type AllocFn = unsafe extern "C" fn(usize) -> *mut c_void;
pub(crate) type ReleaseFn = unsafe extern "C" fn(*mut SharedPtr);
/// A row class's shared-pointer maker, `maker(&shared_ptr, row)`. Its deleter is the class's virtual destructor.
pub(crate) type MakerFn = unsafe extern "C" fn(*mut SharedPtr, *mut c_void) -> *mut SharedPtr;

/// `std::shared_ptr`: the object, then its control block.
#[repr(C)]
pub(crate) struct SharedPtr {
    pub(crate) object: *mut c_void,
    pub(crate) control: *mut c_void,
}

/// The page functions and offsets used to add a row, at the addresses discovery found.
pub(crate) struct Page {
    pub(crate) push: PushFn,
    pub(crate) stack_add: StackAddFn,
    pub(crate) alloc: AllocFn,
    pub(crate) release: ReleaseFn,
    pub(crate) rows_offset: usize,
    pub(crate) slot_stack_offset: usize,
}

/// Retrofit's rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Level,
    SpeedUp,
    /// Physics Quality on a joining client's Gameplay page, showing the level its game runs at.
    HostPhysics,
    /// Keep Advanced on a joining client's Gameplay page, as the host set it.
    HostLevel,
    Readout,
    Skins,
    /// A part's switch on its card in the MODS panel.
    Part(Part),
    /// The community skins switch on the Outfit card in the MODS panel.
    SkinsCard,
}

impl Row {
    /// The row's feature as the log names it.
    fn name(self) -> &'static str {
        match self {
            Self::Level => "physics level",
            Self::SpeedUp => "physics speed-up",
            Self::HostPhysics => "the host's physics quality",
            Self::HostLevel => "the host's physics level",
            Self::Readout => "performance readout",
            Self::Part(part) => part.key(),
            Self::Skins => "community skins",
            Self::SkinsCard => config::COMMUNITY_SKINS_KEY,
        }
    }

    /// The row's page as the log names it.
    fn page(self) -> &'static str {
        match self {
            Self::Level | Self::SpeedUp | Self::HostPhysics | Self::HostLevel => "Gameplay page",
            Self::Readout | Self::Skins => "Display page",
            Self::Part(_) | Self::SkinsCard => "MODS panel",
        }
    }
}

/// Adds a module's row to the page whose rows are `rows`, on the thread building the page, and logs the outcome.
pub(crate) type AddFn = unsafe fn(page: &Page, rows: *mut c_void);

/// One page's rows in page order: the add for each, claimed at most once, and the retarget of the page's call, done
/// once, for the first row claimed.
struct RowAdds<const N: usize> {
    rows: [Row; N],
    adds: [OnceLock<AddFn>; N],
    retarget: OnceLock<Result<(), String>>,
}

impl<const N: usize> RowAdds<N> {
    const fn new(rows: [Row; N]) -> Self {
        Self {
            rows,
            adds: [const { OnceLock::new() }; N],
            retarget: OnceLock::new(),
        }
    }

    /// Claims `row` for `add`. A row already claimed is refused. The first claim runs `retarget`; if that failed,
    /// every claim returns its error.
    fn claim(
        &self,
        row: Row,
        add: AddFn,
        retarget: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let index = self.rows.iter().position(|&known| known == row);
        let index = index.ok_or_else(|| "the page has no such row".to_owned())?;
        self.adds[index]
            .set(add)
            .map_err(|_| "the row was added before".to_owned())?;
        self.retarget.get_or_init(retarget).clone()
    }

    /// Adds every claimed row to `page`, whose rows are `rows`, in page order. A panic in one row's code costs the
    /// page only that row.
    ///
    /// # Safety
    /// `rows` is the page's row vector, on the thread building the page, and `page` holds the game's functions and
    /// offsets.
    unsafe fn add_all(&self, page: &Page, rows: *mut c_void) {
        for (row, add) in self.rows.into_iter().zip(&self.adds) {
            let Some(add) = add.get() else {
                continue;
            };
            // SAFETY: the caller's contract.
            if panic::catch_unwind(AssertUnwindSafe(|| unsafe { add(page, rows) })).is_err() {
                log::line(&format!(
                    "{}: the row's code panicked; the {} goes on without it",
                    row.name(),
                    row.page()
                ));
            }
        }
    }
}

/// Runs `store` for `row` on its own thread, so a click never waits on the disk, and logs the line it returns. Saves
/// run one at a time across all rows, and each writes its feature's value at the moment it runs, so the file ends
/// with the latest value of each.
pub(crate) fn save(row: Row, store: impl FnOnce() -> String + Send + 'static) {
    static SAVING: Mutex<()> = Mutex::new(());
    let spawned = thread::Builder::new()
        .name("retrofit ini".to_owned())
        .spawn(move || {
            let _saving = SAVING.lock().unwrap_or_else(PoisonError::into_inner);
            log::line(&store());
        });
    if let Err(error) = spawned {
        log::line(&format!(
            "{}: set on the {} for this session only, no thread could save it in {} ({error})",
            row.name(),
            row.page(),
            config::FILE_NAME
        ));
    }
}

/// The log line for `row`'s feature set to `value` from its page, given how the save went.
pub(crate) fn saved_line(row: Row, value: &str, saved: io::Result<()>) -> String {
    let (name, page) = (row.name(), row.page());
    match saved {
        Ok(()) => format!(
            "{name}: {value} from the {page}, saved in {}",
            config::FILE_NAME
        ),
        Err(error) => format!(
            "{name}: {value} from the {page}, for this session only: {} could not be written ({error})",
            config::FILE_NAME
        ),
    }
}

#[derive(Debug)]
enum PageError {
    OutsideImage,
    /// An instruction an offset is read from has an unexpected shape, so discovery accepted the wrong body (a
    /// Retrofit bug).
    Shape(&'static str),
    Call(&'static str, RetargetError),
}

impl fmt::Display for PageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutsideImage => f.write_str("a page site lies outside the exe's image"),
            Self::Shape(what) => write!(f, "{what} (a Retrofit bug)"),
            Self::Call(what, error) => write!(f, "the {what}: {error}"),
        }
    }
}

fn address(image: &Image, site: &Site) -> Result<usize, PageError> {
    image.place(site.rva).ok_or(PageError::OutsideImage)
}

impl Page {
    /// The page's functions at `functions`, with its offsets. An offset is `None` when the instruction it is read
    /// from had an unexpected shape.
    fn at(
        image: &Image,
        functions: &RowFunctionSites,
        rows_offset: Option<usize>,
        slot_stack_offset: Option<usize>,
    ) -> Result<Self, PageError> {
        let shape = |offset: Option<usize>, what| offset.ok_or(PageError::Shape(what));
        // SAFETY: each address is the game function discovery matched against the reference body, of the type named.
        Ok(unsafe {
            Self {
                push: mem::transmute::<usize, PushFn>(address(image, &functions.push)?),
                stack_add: mem::transmute::<usize, StackAddFn>(address(
                    image,
                    &functions.stack_add,
                )?),
                alloc: mem::transmute::<usize, AllocFn>(address(image, &functions.alloc)?),
                release: mem::transmute::<usize, ReleaseFn>(address(image, &functions.release)?),
                rows_offset: shape(rows_offset, "the page's rows")?,
                slot_stack_offset: shape(slot_stack_offset, "the page's slot stack")?,
            }
        })
    }

    /// A slot for a new row, stacked under the last one, from the page whose rows are `rows`.
    ///
    /// # Safety
    /// `rows` is the page's row vector, on the thread building the page.
    pub(crate) unsafe fn slot(&self, rows: *mut c_void) -> Result<*mut c_void, &'static str> {
        let page = rows.wrapping_byte_sub(self.rows_offset);
        // SAFETY: the page's slot stack, at the offset the page's own code uses.
        let slot = unsafe { (self.stack_add)(page.wrapping_byte_add(self.slot_stack_offset)) };
        (!slot.is_null())
            .then_some(slot)
            .ok_or("the page's stack gave no slot")
    }

    /// `size` bytes from the game's `operator new`, for an object the game later frees with its own delete: a row
    /// (deleted by its destructor) or a dropdown item's value (deleted by its Holder).
    ///
    /// # Safety
    /// On the thread building the page.
    pub(crate) unsafe fn alloc(&self, size: usize) -> Result<*mut c_void, &'static str> {
        // SAFETY: the game's allocator.
        let row = unsafe { (self.alloc)(size) };
        (!row.is_null())
            .then_some(row)
            .ok_or("the game's allocator gave no memory")
    }

    /// Hands `row` to the page whose rows are `rows` the way the page does it: a shared pointer from the class's
    /// `maker` (which destroys the row through its vtable), a copy pushed into the rows, then our reference released.
    ///
    /// # Safety
    /// `row` is a constructed row of `maker`'s class, `rows` the page's row vector, on the thread building the page.
    pub(crate) unsafe fn own(&self, rows: *mut c_void, row: *mut c_void, maker: MakerFn) {
        let mut shared = SharedPtr {
            object: ptr::null_mut(),
            control: ptr::null_mut(),
        };
        // SAFETY: the caller's contract.
        unsafe {
            maker(&mut shared, row);
            (self.push)(rows, &shared);
            (self.release)(&mut shared);
        }
    }
}

#[cfg(test)]
pub(crate) mod test_page;
#[cfg(test)]
mod tests;
