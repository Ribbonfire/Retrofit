//! Community skins as items of the game's own character menu. All pieces live in one table (`table`), and each is
//! drawn from a content folder the game knows as `$CONTENT_<key>`, the same way it knows a mod's. Three of the game's
//! calls are retargeted at process attach (`build::PieceSites`):
//!
//! - the folder setup's call of `DirectoryManager::register`: after the game's own variable, Retrofit's folder is
//!   registered with the same manager, which later receives each skin's folder too;
//! - the manager init's call of the item loader: after the game's items, the player's skins are read (Steam has
//!   reported the player's subscriptions by then) and their pieces go in through the game's own map insert and list
//!   growth. Each piece is a copy of a vanilla record of its category with our uuid, name and rends (the female one,
//!   plus the male one where the piece has it), so every string and node is allocated and freed by the game's heap,
//!   never ours;
//! - the sanitizer's call of the integrity check, whose file checks our rends cannot pass: it passes our items and
//!   leaves every other item to the game's own check.
//!
//! No piece goes in before its folder is registered, so no item names a file the game cannot find; a game without
//! Retrofit resets a slot it does not know to the category's default. Once the kill switch trips, the game's integrity
//! check judges our items too. Skins that only another player wears come in later (`seen`).

#[cfg(test)]
mod fixture;
mod frames;
mod guard;
mod icons;
mod layers;
mod lists;
mod names;
mod outfit;
mod own_look;
mod pool;
mod records;
mod redress;
mod seen;
mod share;
mod skin_files;
mod slots;
mod smrtx;
mod switch;
mod table;
#[cfg(test)]
mod tests;
mod under;
mod wire;

use std::ffi::{CString, c_void};
use std::mem;
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::ptr;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicPtr, Ordering};

use retrofit_skins::files::Skin;

use self::lists::Lists;
use self::records::{GrowFn, Record};
use self::table::{Pieces, Table};
use crate::game::build::{NODE_RECORD, PieceSites, item};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::content_folder::{self, RegisterFn};
use crate::hooks::msvc::MsvcString;
use crate::module::Pinned;
use crate::patch::call;
use crate::{kill_switch, log};

type LoaderFn = unsafe extern "C-unwind" fn(manager: *mut u8, path: *const MsvcString) -> usize;
type InsertFn = unsafe extern "C-unwind" fn(
    map: *mut u8,
    out: *mut [usize; 2],
    key: *const u8,
    value: *const u8,
) -> *mut c_void;
type IntegrityFn = unsafe extern "C-unwind" fn(entry: *const u8, owner: *const u8, male: u8) -> u8;

pub use self::frames::{content as own_content, write as write_frames};
pub use self::guard::install as install_guard;
pub use self::icons::install as install_icons;
pub use self::layers::install as install_layers;
pub use self::names::install as install_names;
pub use self::redress::{install as install_redress, take_menu_request};
pub use self::seen::{Others, look_for};
pub use self::skin_files::content as skin_content;
pub use self::smrtx::{Outcome as SmrtxOutcome, install as install_smrtx};
pub use self::switch::{init_skins, show_skins, skins_shown};
pub use self::table::{Content, is_skin_item, skin_items};
pub use self::wire::install as install_wire;

static HOOK: OnceLock<Hook> = OnceLock::new();
/// The game's DirectoryManager, from the folder setup on: it lives for the process.
static DIRECTORIES: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

/// What the pieces are made of.
pub struct Source {
    /// Retrofit's folder, `DLLModules\Retrofit`.
    pub folder: PathBuf,
    /// The same folder under the key the frames and the skins' rends are read by.
    pub content: Content,
    /// Reads the player's skins; called as the game loads its items.
    pub skins: Box<dyn Fn() -> Vec<Skin> + Send + Sync>,
}

struct Hook {
    loader: LoaderFn,
    insert: InsertFn,
    grow: GrowFn,
    integrity: IntegrityFn,
    register: RegisterFn,
    source: Source,
}

/// Retargets the three calls to the detours that put `source`'s skins in; `_pinned` keeps the detours loaded for good.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs those calls yet
/// (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &PieceSites,
    source: Source,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let (loader, insert, grow) = (
        address(sites.loader.rva)?,
        address(sites.insert.rva)?,
        address(sites.grow.rva)?,
    );
    let (integrity, register) = (address(sites.integrity.rva)?, address(sites.register.rva)?);
    let calls = [
        (address(sites.integrity_call.rva)?, integrity),
        (address(sites.register_call.rva)?, register),
        (address(sites.loader_call.rva)?, loader),
    ];
    // SAFETY: each address is the game function discovery matched against the reference body, of the type named.
    let hook = unsafe {
        Hook {
            loader: mem::transmute::<usize, LoaderFn>(loader),
            insert: mem::transmute::<usize, InsertFn>(insert),
            grow: mem::transmute::<usize, GrowFn>(grow),
            integrity: mem::transmute::<usize, IntegrityFn>(integrity),
            register: mem::transmute::<usize, RegisterFn>(register),
            source,
        }
    };
    HOOK.set(hook).map_err(|_| InstallError::AlreadyInstalled)?;
    // The integrity check first and the loader last: until the loader's call is ours no item of ours exists, so a
    // call that could not be retargeted leaves the game as it was.
    let detours: [(&str, usize); 3] = [
        (
            "the integrity check's call",
            integrity_detour as IntegrityFn as usize,
        ),
        (
            "the folder register's call",
            register_detour as RegisterFn as usize,
        ),
        ("the item loader's call", loader_detour as LoaderFn as usize),
    ];
    for ((site, expected), (which, detour)) in calls.into_iter().zip(detours) {
        // SAFETY: a verified call in the exe's code, which stays loaded; no thread runs it yet (the caller's
        // contract); each detour takes its function's arguments and passes them on.
        unsafe { call::retarget(site as *mut u8, expected, detour) }
            .map_err(InstallError::at(which))?;
    }
    Ok(())
}

fn hook() -> &'static Hook {
    // The detours run only once HOOK is set: they are reached through calls retargeted after it. Without the game's
    // functions there is nothing to pass on to.
    HOOK.get().unwrap_or_else(|| std::process::abort())
}

// # Safety
// Called from the folder setup's call site, with `DirectoryManager::register`'s arguments.
unsafe extern "C-unwind" fn register_detour(
    manager: *mut c_void,
    name: *const MsvcString,
    folder: *const MsvcString,
) -> usize {
    let hook = hook();
    // SAFETY: the game's own call, passed through with its own arguments.
    let answer = unsafe { (hook.register)(manager, name, folder) };
    if DIRECTORIES.load(Ordering::Acquire).is_null() && !kill_switch::tripped() {
        // SAFETY: the same manager the game registers with, on its own thread.
        let taken = unsafe { hook.register(manager, &hook.source.content) };
        log::line(&registered_line(&hook.source.content, taken));
        // Without Retrofit's folder the game cannot find any skin's rends, so no skin goes in.
        if taken {
            DIRECTORIES.store(manager, Ordering::Release);
        }
    }
    answer
}

// # Safety
// Called from the manager init's call site, with the item loader's arguments.
unsafe extern "C-unwind" fn loader_detour(manager: *mut u8, path: *const MsvcString) -> usize {
    let hook = hook();
    // SAFETY: the game's own call, passed through with its own arguments.
    let answer = unsafe { (hook.loader)(manager, path) };
    // A second run would find the first run's pieces already in the map and publish a poorer table over theirs.
    if kill_switch::tripped() || table::get().is_some() {
        return answer;
    }
    let directories = DIRECTORIES.load(Ordering::Acquire);
    if directories.is_null() {
        log::line("outfit pieces: none, the game does not know Retrofit's folder");
        return answer;
    }
    // Our own reckoning runs inside `catch_unwind`; the game's functions, which may throw, run outside it.
    let Ok(read) = panic::catch_unwind(AssertUnwindSafe(|| hook.source.read())) else {
        log::line("outfit pieces: none, Retrofit's code panicked while reading the skins");
        return answer;
    };
    let mut table = Table::default();
    for made in read {
        if let Some(why) = table.refusal(&made.pieces) {
            log::line(&format!("skins: item {} left out, {why}", made.item));
            continue;
        }
        // SAFETY: the manager the folder setup registered with, which lives for the process.
        let taken = unsafe { hook.register(directories, &made.content) };
        if !taken {
            log::line(&registered_line(&made.content, taken));
            continue;
        }
        guard::watch(made.guarded);
        table.pieces.extend(made.pieces);
    }
    // SAFETY: the manager the loader just filled, on the thread that owns it.
    let planned = panic::catch_unwind(AssertUnwindSafe(|| unsafe {
        (table.pieces.iter())
            .map(|piece| records::plan(manager, piece))
            .collect::<Vec<_>>()
    }));
    let Ok(planned) = planned else {
        log::line("outfit pieces: none, Retrofit's code panicked while copying the items");
        return answer;
    };
    let mut missing = Vec::new();
    let mut templates = vec![None; table.pieces.len()];
    for ((piece, planned), template) in table.pieces.iter().zip(planned).zip(&mut templates) {
        match planned {
            // SAFETY: the same manager; the record is a full copy of one of its own.
            Some(planned) if unsafe { hook.add(manager, piece.category, &planned.record) } => {
                *template = Some(planned.template);
            }
            _ => missing.push(piece.name.as_str()),
        }
    }
    log::line(&added_line(table.pieces.len(), &missing));
    // SAFETY: the same manager, on the same thread; the insert copies the record.
    let spares = unsafe { pool::fill(manager, |record| hook.insert(manager, record)) };
    if spares < pool::SPARES {
        log::line(&format!(
            "outfit pieces: room for {spares} pieces of other players' skins, not {}",
            pool::SPARES
        ));
    }
    table::publish(Pieces {
        table,
        templates,
        // SAFETY: the manager the loader filled, which lives for the process; ours are in.
        lists: unsafe { Lists::new(manager) },
    });
    answer
}

// # Safety
// Called from the sanitizer's call site, with the integrity check's arguments.
unsafe extern "C-unwind" fn integrity_detour(entry: *const u8, owner: *const u8, male: u8) -> u8 {
    let hook = hook();
    // SAFETY: the sanitizer passes a live record, which starts with its uuid.
    let uuid = unsafe { std::slice::from_raw_parts(entry.add(item::UUID), 16) };
    if !kill_switch::tripped() && table::get().is_some_and(|pieces| pieces.table.is_ours(uuid)) {
        return 1;
    }
    // SAFETY: the game's own call, passed through with its own arguments.
    unsafe { (hook.integrity)(entry, owner, male) }
}

impl Source {
    /// Reads the player's skins and writes their rends, deleting the rends of every other item.
    fn read(&self) -> Vec<skin_files::Made> {
        let made: Vec<_> = (self.skins)()
            .iter()
            .filter_map(|skin| {
                skin_files::make(skin, &self.folder, false)
                    .inspect_err(|why| {
                        log::line(&format!("skins: item {} left out, {why}", skin.item));
                    })
                    .ok()
            })
            .collect();
        let items: Vec<u64> = made.iter().map(|made| made.item).collect();
        if let Err(error) = skin_files::forget_others(&self.folder, &items) {
            log::line(&format!(
                "skins: the rends of skins no longer here could not be deleted: {error}"
            ));
        }
        made
    }
}

impl Hook {
    /// Registers `content` with the game's DirectoryManager `directories` and returns whether the game took it.
    ///
    /// # Safety
    /// `directories` is the game's live DirectoryManager, whose registration locks it.
    unsafe fn register(&self, directories: *mut c_void, content: &Content) -> bool {
        let texts = (
            CString::new(content.variable()),
            CString::new(content.folder.as_str()),
        );
        let (Ok(name), Ok(folder)) = texts else {
            return false;
        };
        // SAFETY: the caller's contract; the register discovery found.
        unsafe { content_folder::register(self.register, directories, &name, &folder) }
    }

    /// Puts `record` into the item map and `category`'s list through the game's own routines. Returns false when its
    /// uuid is already in the map.
    ///
    /// # Safety
    /// `manager` is the filled customization manager, used only on the thread that runs its init.
    unsafe fn add(&self, manager: *mut u8, category: usize, record: &Record) -> bool {
        // SAFETY: the caller's contract.
        let Some(entry) = (unsafe { self.insert(manager, record) }) else {
            return false;
        };
        // SAFETY: the caller's contract; the list's growth is the game's own.
        unsafe { records::push(records::list(manager, category), entry, self.grow) };
        true
    }

    /// Puts `record` into the item map and returns its address there, or `None` when its uuid is already in the map.
    ///
    /// # Safety
    /// As `add`.
    unsafe fn insert(&self, manager: *mut u8, record: &Record) -> Option<usize> {
        let mut out = [0_usize; 2];
        let key = record.0.as_ptr();
        // SAFETY: the item map is the manager itself; the key is the record's own uuid; the record is only read, its
        // strings copied by the game's own constructor.
        unsafe { (self.insert)(manager, &mut out, key, key) };
        (out[1] & 0xff != 0).then_some(out[0] + NODE_RECORD)
    }
}

fn registered_line(content: &Content, taken: bool) -> String {
    let name = content.variable();
    if taken {
        format!("outfit pieces: the game knows {name}")
    } else {
        format!("outfit pieces: the game turned {name} down; its pieces stay out")
    }
}

fn added_line(pieces: usize, missing: &[&str]) -> String {
    let not_in = if missing.is_empty() {
        String::new()
    } else {
        format!("; not in: {}", missing.join(", "))
    };
    format!(
        "outfit pieces: {} of {pieces} outfit pieces in the character menu{not_in}",
        pieces - missing.len()
    )
}
