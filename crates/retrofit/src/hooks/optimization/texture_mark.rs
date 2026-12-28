//! Marks the meshes and textures of a model once per list of visible parts instead of once per part.
//!
//! The game streams detail in on demand. For every part in sight, in every view of a frame, it walks the part's levels
//! of detail and marks their buffers and textures with the frame of the last use and the largest size wanted, both with
//! locked writes. A big creation has thousands of parts of only a few models, so nearly every mark stores what is
//! already there, while the threads working on the views contend for the same cache lines. That is half the time of
//! listing the parts of a vehicle.
//!
//! The lever retargets the two calls that mark a level. While a list is being made it remembers which levels it marked
//! and at what size, and skips a level already marked at that size or a larger one. For the others it makes the game's
//! marks itself, writing only the values that differ. A skipped mark cannot be lost: the game resets the sizes in one
//! place only, on the main thread between two frames, never while a list is made.
//!
//! The call of the function that makes a list is retargeted too, to know where a list begins and ends. Outside of a
//! list the game's own marking runs.
//!
//! In check mode the game makes every mark. A level the lever would have skipped must need no mark before the game's
//! call, and every level must need none after it.
//!
//! Nothing here logs: each list adds its counts to `stats` when it is done.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::mem;
use std::ptr;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use crate::config::LeverMode;
use crate::game::build::TextureMarkSites;
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::call;
use crate::speed_up;
use crate::stats::{self, TextureMarkCounters};

#[cfg(test)]
mod tests;

/// A model's level of detail. Only the fields read here are named.
#[repr(C)]
struct Level {
    first_mesh: *const Mesh,
    last_mesh: *const Mesh,
    _between: [u8; 0x10],
    first_buffer: *const LevelBuffer,
    last_buffer: *const LevelBuffer,
}

/// One mesh of a level, with its material.
#[repr(C)]
struct Mesh {
    _before: [u8; 0x78],
    /// Null where the material has no buffer.
    buffers: [*const Resource; 4],
    _between: [u8; 0xb8 - 0x98],
    /// The mesh's own buffer, or null.
    own: *const Resource,
    _then: [u8; 0x108 - 0xc0],
    first_texture: *const *const Texture,
    last_texture: *const *const Texture,
    _after: [u8; 0x128 - 0x118],
}

#[repr(C)]
struct LevelBuffer {
    _before: usize,
    buffer: *const Resource,
    _after: [u8; 0x18],
}

#[repr(C)]
struct Resource {
    _before: [u8; 0x80],
    mark: Mark,
}

#[repr(C)]
struct Texture {
    _before: [u8; 0xb0],
    mark: Mark,
}

/// The frame of the last use, and as `f32` bits the largest size wanted since the game last reset it.
#[repr(C)]
struct Mark {
    frame: AtomicUsize,
    size: AtomicU32,
}

const _: () = {
    assert!(mem::offset_of!(Level, first_buffer) == 0x20);
    assert!(size_of::<Mesh>() == 0x128);
    assert!(mem::offset_of!(Mesh, buffers) == 0x78);
    assert!(mem::offset_of!(Mesh, own) == 0xb8);
    assert!(mem::offset_of!(Mesh, first_texture) == 0x108);
    assert!(size_of::<LevelBuffer>() == 0x28);
    assert!(mem::offset_of!(LevelBuffer, buffer) == 8);
    assert!(mem::offset_of!(Resource, mark) == 0x80);
    assert!(mem::offset_of!(Texture, mark) == 0xb0);
    assert!(mem::offset_of!(Mark, size) == 8);
};

/// The `what` both calls pass: the meshes' own buffers and their materials', the textures, and the level's buffers.
const ALL: u8 = 7;

/// Lists the parts in sight. Arguments: what to list, the parts, the lists, the view, and which lists count.
type ListFn =
    unsafe extern "C-unwind" fn(*const c_void, *const c_void, *mut c_void, *const c_void, usize);
/// Arguments: the level, the frame, the size, and which of its resources to mark.
type MarkFn = unsafe extern "C-unwind" fn(*const Level, usize, f32, u8);

struct Hook {
    list: ListFn,
    mark: MarkFn,
    mode: LeverMode,
}

// Set once, before any call is retargeted.
static HOOK: OnceLock<Hook> = OnceLock::new();

thread_local! {
    static LIST: List = const { List::new() };
}

/// The state of the list this thread is making.
struct List {
    /// Off while no list is being made.
    mode: Cell<LeverMode>,
    marked: RefCell<Marked>,
    levels: Cell<u64>,
    left_out: Cell<u64>,
    equal: Cell<u64>,
    differed: Cell<u64>,
}

impl List {
    const fn new() -> Self {
        Self {
            mode: Cell::new(LeverMode::Off),
            marked: RefCell::new(Marked::NONE),
            levels: Cell::new(0),
            left_out: Cell::new(0),
            equal: Cell::new(0),
            differed: Cell::new(0),
        }
    }
}

/// The levels marked for the current list, hashed by address. Two levels that share a place evict each other and are
/// simply marked again.
struct Marked {
    /// The current list's number; entries with an older one are stale.
    list: u64,
    levels: [MarkedLevel; Self::PLACES],
}

#[derive(Clone, Copy)]
struct MarkedLevel {
    list: u64,
    level: *const Level,
    frame: usize,
    size: f32,
}

impl Marked {
    const PLACES: usize = 256;

    const NONE: Self = Self {
        list: 0,
        levels: [MarkedLevel {
            list: 0,
            level: ptr::null(),
            frame: 0,
            size: 0.0,
        }; Self::PLACES],
    };

    /// Returns whether `level` was already marked for this list with `frame` and at least `size`, and records it if
    /// not.
    fn holds(&mut self, level: *const Level, frame: usize, size: f32) -> bool {
        // Levels lie in arrays of 0x58 bytes each; the multiplier spreads them over the places.
        let spread = (level.addr() as u64 >> 3).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let place = &mut self.levels[(spread >> 56) as usize];
        if place.list == self.list && place.level == level && place.frame == frame {
            if size <= place.size {
                return true;
            }
            // False for a NaN size, which marks no size.
            if size > place.size {
                place.size = size;
            }
            return false;
        }
        if !size.is_nan() {
            *place = MarkedLevel {
                list: self.list,
                level,
                frame,
                size,
            };
        }
        false
    }
}

/// Retargets the call that makes a list and the two calls that mark a level to the detours, which `_pinned` keeps
/// loaded for good. `mode` is on or check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and nothing is drawn yet, so no thread runs the calls
/// while they are rewritten (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &TextureMarkSites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let list = address(sites.list.rva)?;
    let list_call = address(sites.list_call.rva)?;
    let mark = address(sites.mark.rva)?;
    let first_call = address(sites.first_call.rva)?;
    let last_call = address(sites.last_call.rva)?;
    // SAFETY: discovery found each function by its reference body, and it has the type named.
    let hook = unsafe {
        Hook {
            list: mem::transmute::<usize, ListFn>(list),
            mark: mem::transmute::<usize, MarkFn>(mark),
            mode,
        }
    };
    HOOK.set(hook).map_err(|_| InstallError::AlreadyInstalled)?;
    let mark_detour: MarkFn = mark_detour;
    for (site, what) in [
        (first_call, "the marks of the levels in reserve"),
        (last_call, "the marks of the level shown"),
    ] {
        // SAFETY: the caller's contract. The detour takes the function's arguments.
        unsafe { call::retarget(site as *mut u8, mark, mark_detour as usize) }
            .map_err(InstallError::at(what))?;
    }
    let list_detour: ListFn = list_detour;
    // SAFETY: as above. Until this call is retargeted the mark detour passes everything on to the game.
    unsafe { call::retarget(list_call as *mut u8, list, list_detour as usize) }
        .map_err(InstallError::at("the list of the parts in sight"))
}

// # Safety
// Called from the game's task in place of its list function, with that call's arguments.
unsafe extern "C-unwind" fn list_detour(
    what: *const c_void,
    parts: *const c_void,
    lists: *mut c_void,
    view: *const c_void,
    which: usize,
) {
    // Set before the call was retargeted.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    LIST.with(|list| {
        within(
            list,
            speed_up::lever(hook.mode),
            &stats::TEXTURE_MARK,
            // SAFETY: the game's own arguments.
            || unsafe { (hook.list)(what, parts, lists, view, which) },
        );
    });
}

// # Safety
// Called in place of the game's mark function while it chooses a part's level, with that call's arguments.
unsafe extern "C-unwind" fn mark_detour(level: *const Level, frame: usize, size: f32, what: u8) {
    // Set before the call was retargeted.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the game's own arguments.
    LIST.with(|list| unsafe { mark(hook.mark, list, level, frame, size, what) });
}

/// Runs `make`, which makes one list, with `mark` working in `mode` meanwhile, and adds the list's counts to
/// `counters`.
fn within(list: &List, mode: LeverMode, counters: &TextureMarkCounters, make: impl FnOnce()) {
    /// Ends the list, on unwinding too.
    struct End<'a>(&'a List, &'a TextureMarkCounters);
    impl Drop for End<'_> {
        fn drop(&mut self) {
            let Self(list, counters) = self;
            list.mode.set(LeverMode::Off);
            counters.levels.add(list.levels.take());
            counters.left_out.add(list.left_out.take());
            counters.equal.add(list.equal.take());
            counters.differed.add(list.differed.take());
        }
    }
    list.marked.borrow_mut().list += 1;
    list.mode.set(mode);
    let _end = End(list, counters);
    make();
}

/// Marks a level for the current list. Outside of a list, or when only some resources are to be marked, calls the
/// game's function.
///
/// # Safety
/// The arguments are valid for `by_game`, which is the game's function or behaves like it.
unsafe fn mark(
    by_game: MarkFn,
    list: &List,
    level: *const Level,
    frame: usize,
    size: f32,
    what: u8,
) {
    let mode = list.mode.get();
    if mode == LeverMode::Off || what != ALL {
        // SAFETY: the caller's contract.
        return unsafe { by_game(level, frame, size, what) };
    }
    list.levels.set(list.levels.get() + 1);
    let needless = list.marked.borrow_mut().holds(level, frame, size);
    if needless {
        list.left_out.set(list.left_out.get() + 1);
    }
    if mode == LeverMode::Check {
        // SAFETY: the caller's contract, for all three calls.
        let settled = unsafe {
            let before = !needless || settled(level, frame, size);
            by_game(level, frame, size, what);
            before && settled(level, frame, size)
        };
        let count = if settled { &list.equal } else { &list.differed };
        count.set(count.get() + 1);
    } else if !needless {
        // SAFETY: the caller's contract.
        unsafe { each_mark(level, |mark| mark.raise(frame, size)) };
    }
}

/// Whether marking the level again would change nothing.
///
/// # Safety
/// `level` is a live level.
unsafe fn settled(level: *const Level, frame: usize, size: f32) -> bool {
    let mut settled = true;
    // SAFETY: the caller's contract.
    unsafe { each_mark(level, |mark| settled &= mark.says(frame, size)) };
    settled
}

/// Calls `each` with every mark of a level, in the game's order.
///
/// # Safety
/// `level` is a live level, and nothing changes it while parts are listed.
unsafe fn each_mark(level: *const Level, mut each: impl FnMut(&Mark)) {
    // SAFETY: the caller's contract. The array ends are the game's own, and it tests the same pointers for null.
    unsafe {
        let level = &*level;
        let mut mesh = level.first_mesh;
        while mesh != level.last_mesh {
            let it = &*mesh;
            for buffer in [it.own].into_iter().chain(it.buffers) {
                if let Some(buffer) = buffer.as_ref() {
                    each(&buffer.mark);
                }
            }
            let mut texture = it.first_texture;
            while texture != it.last_texture {
                if let Some(texture) = (*texture).as_ref() {
                    each(&texture.mark);
                }
                texture = texture.add(1);
            }
            mesh = mesh.add(1);
        }
        let mut buffer = level.first_buffer;
        while buffer != level.last_buffer {
            each(&(*(*buffer).buffer).mark);
            buffer = buffer.add(1);
        }
    }
}

impl Mark {
    /// Marks a use in `frame` at `size`, writing only what changes.
    fn raise(&self, frame: usize, size: f32) {
        if self.frame.load(Ordering::Acquire) != frame {
            self.frame.store(frame, Ordering::Release);
        }
        let mut wanted = self.size.load(Ordering::Acquire);
        // False when either size is NaN, as in the game.
        while size > f32::from_bits(wanted) {
            match self.size.compare_exchange_weak(
                wanted,
                size.to_bits(),
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return,
                Err(other) => wanted = other,
            }
        }
    }

    /// Whether marking a use in `frame` at `size` would change nothing.
    fn says(&self, frame: usize, size: f32) -> bool {
        let larger = size > f32::from_bits(self.size.load(Ordering::Acquire));
        self.frame.load(Ordering::Acquire) == frame && !larger
    }
}
