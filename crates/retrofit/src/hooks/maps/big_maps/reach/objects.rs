//! The objects' window for the editor's part. Both calls to the window come here, and while it runs for that part the
//! game's radii and cell tables hold the editor's rows; the original rows are put back when it returns. The window
//! reads the tables only while it runs (`game::build::big_maps` lists every read), and a lock keeps every other part's
//! window out of them meanwhile: the other parts share the game's rows, the editor's window has the tables to itself.
//!
//! The lock is held across the game's window. That is safe as long as no caller of the window holds a lock the window
//! takes. Its two callers are the surface's job body and its centre-now path, which SetCentre keeps apart for any one
//! surface, and each calls it directly between the surface's other windows, with no lock taken around the call (their
//! digests pin that code).

use std::ptr;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError, RwLock};

use super::Reach;
use crate::game::build::{LEVELS, SIZES};
use crate::patch::call::{self, RetargetError};

/// `void window(part, centre, x, y, now)`; neither call uses a result. "C-unwind" so a C++ exception thrown by the
/// game passes through.
type WindowFn =
    unsafe extern "C-unwind" fn(part: *mut u8, centre: *mut u8, x: f32, y: f32, now: u8);

type Radii = [f32; LEVELS * SIZES];
type Cells = [i32; LEVELS];

/// The addresses of the game's tables.
pub struct Tables {
    pub radii: usize,
    pub cells: usize,
}

struct Game {
    window: WindowFn,
    tables: Tables,
}

/// The editor's objects part and its rows.
#[derive(Clone, Copy)]
struct Editor {
    part: usize,
    radii: Radii,
    cells: Cells,
}

static GAME: OnceLock<Game> = OnceLock::new();
static EDITOR: Mutex<Option<Editor>> = Mutex::new(None);
/// Held while a window reads the tables: shared while they hold the game's rows, exclusive with the editor's.
static TABLES: RwLock<()> = RwLock::new(());

/// Points both calls at the detour.
///
/// # Safety
/// `calls` are the exe's two `call rel32` to `window`, the game's objects' window, in code that stays loaded; no other
/// thread runs them yet (`call::retarget_all`); `tables` are in the exe's writable data.
pub unsafe fn install(
    calls: [usize; 2],
    window: usize,
    tables: Tables,
) -> Result<(), RetargetError> {
    let game = Game {
        // SAFETY: the game's window, which discovery matched against the reference body; the signature is the one
        // both calls use (rcx, rdx, xmm2, xmm3 and a byte at [rsp + 0x20]), which their callers' digests pin.
        window: unsafe { std::mem::transmute::<usize, WindowFn>(window) },
        tables,
    };
    // The parent's `INSTALLED` allows one install; a second call would find GAME set and the calls already
    // retargeted.
    let _ = GAME.set(game);
    let detour: WindowFn = detour;
    // SAFETY: the caller's contract; the detour takes the window's arguments and returns as it does.
    unsafe { call::retarget_all(&calls.map(|call| call as *mut u8), window, detour as usize) }
}

/// Sets the editor's objects part (0 for none) and the reach it gets.
pub fn follow(part: usize, reach: Reach) {
    *editor() = (part != 0).then_some(Editor {
        part,
        radii: reach.radii,
        cells: reach.cells,
    });
}

pub fn forget() {
    *editor() = None;
}

fn editor() -> MutexGuard<'static, Option<Editor>> {
    EDITOR.lock().unwrap_or_else(PoisonError::into_inner)
}

// # Safety
// Reached only through the retargeted calls, with the window's arguments, once `GAME` is set.
unsafe extern "C-unwind" fn detour(part: *mut u8, centre: *mut u8, x: f32, y: f32, now: u8) {
    // The calls are retargeted only after GAME is set; without the game's window there is nothing to forward to.
    let Some(game) = GAME.get() else {
        std::process::abort()
    };
    let editor = (*editor()).filter(|editor| editor.part == part as usize);
    let Some(editor) = editor else {
        let _shared = TABLES.read().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: the game's window with the arguments its caller passed.
        return unsafe { (game.window)(part, centre, x, y, now) };
    };
    let _alone = TABLES.write().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: the tables are in the exe's writable data (`install`'s contract); no other window reads them while the
    // lock is held exclusively.
    let _rows = unsafe { Rows::put(&game.tables, &editor.radii, &editor.cells) };
    // SAFETY: as above; an exception the window throws unwinds through here and `_rows` puts the rows back.
    unsafe { (game.window)(part, centre, x, y, now) }
}

/// Holds the editor's rows in the tables until dropped, then restores the previous rows.
struct Rows<'a> {
    tables: &'a Tables,
    found: (Radii, Cells),
}

impl<'a> Rows<'a> {
    // # Safety
    // `tables` are in writable data, and nothing else reads or writes them while the result lives.
    unsafe fn put(tables: &'a Tables, radii: &Radii, cells: &Cells) -> Self {
        // SAFETY: the caller's contract.
        let found = unsafe {
            (
                ptr::read_volatile(tables.radii as *const Radii),
                ptr::read_volatile(tables.cells as *const Cells),
            )
        };
        // SAFETY: the caller's contract.
        unsafe { write(tables, radii, cells) };
        Self { tables, found }
    }
}

impl Drop for Rows<'_> {
    fn drop(&mut self) {
        let (radii, cells) = &self.found;
        // SAFETY: `put`'s contract holds while this lives.
        unsafe { write(self.tables, radii, cells) };
    }
}

// # Safety
// As for `Rows::put`.
unsafe fn write(tables: &Tables, radii: &Radii, cells: &Cells) {
    // SAFETY: the caller's contract. Volatile, so the writes are not moved past the window's next read.
    unsafe {
        ptr::write_volatile(tables.radii as *mut Radii, *radii);
        ptr::write_volatile(tables.cells as *mut Cells, *cells);
    }
}

#[cfg(test)]
mod tests;
