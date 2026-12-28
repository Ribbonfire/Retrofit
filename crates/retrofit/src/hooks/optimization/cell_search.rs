//! Searches the parts of one ground square four at a time.
//!
//! For each 64 x 64 square of the ground the client keeps a list of the parts whose boxes lie over it. When a body is
//! created, as it is when a creation goes on the lift, each of its parts is added to the lists of its squares. Before
//! that the game scans the whole list to see whether the part is already there. A building of 28 870 parts covers only
//! a few squares. Putting it on the lift froze the picture for 422 ms with the game's search and 334 ms with this one.
//!
//! The lever takes over the call that adds a part to one square. The game's own functions still find the square and
//! append to its list; the lever does only the search between them. A square without a list yet is left to the game.
//!
//! In check mode the game adds the part. The change in its list is compared with the search result and with the entry
//! the lever would have appended. The mark that says a square has changed is not compared, since the lever sets it with
//! the game's own call.

use std::arch::x86_64::{
    __m128i, _mm_and_si128, _mm_castsi128_ps, _mm_cmpeq_epi32, _mm_loadu_si128, _mm_movemask_ps,
    _mm_set1_epi64x,
};
use std::ffi::c_void;
use std::mem;
use std::slice;
use std::sync::OnceLock;

use crate::config::LeverMode;
use crate::game::build::CellSearchSites;
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::call;
use crate::speed_up;
use crate::stats::{self, CellSearchCounters};

#[cfg(test)]
mod tests;

/// A part in a square's list, packed into one number: a byte for its kind, three bytes of padding, and its id.
type Entry = u64;

/// The bytes of an entry that the game compares: everything but the padding.
const COMPARED: u64 = 0xffff_ffff_0000_00ff;

/// How many entries are compared in one step.
const STEP: usize = 4;

/// The coordinates of a square in the grid.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Square {
    x: i32,
    y: i32,
}

/// The fields of the game's `std::unordered_map` of squares that are read here.
#[repr(C)]
struct Squares {
    max_load: f32,
    _padding: u32,
    /// The list's head node, which a failed search returns.
    end: *mut Node,
}

/// A map node: one square and its parts.
#[repr(C)]
struct Node {
    links: [*mut Node; 2],
    square: Square,
    parts: Parts,
}

/// The first of a square's two `std::vector`s. The second holds the parts' boxes and is touched only by the game.
#[repr(C)]
struct Parts {
    first: *const Entry,
    last: *const Entry,
}

/// The grid of squares, up to its map. The set of changed squares follows at `CHANGED`.
#[repr(C)]
struct Grid {
    _table: usize,
    squares: Squares,
}

/// The offset of the set of changed squares in the grid.
const CHANGED: usize = 0x48;

const _: () = {
    assert!(mem::offset_of!(Grid, squares) == 0x8);
    assert!(mem::offset_of!(Squares, end) == 0x8);
    assert!(mem::offset_of!(Node, square) == 0x10);
    assert!(mem::offset_of!(Node, parts) == 0x18);
    assert!(mem::offset_of!(Parts, last) == 0x8);
};

/// The return value of the game's set insertion: an iterator and whether the square was new. Never read.
#[repr(C, align(16))]
struct Marked([u8; 16]);

/// Adds a part to a square. Takes the grid, the square, the part and its box.
type AddFn = unsafe extern "C-unwind" fn(*mut Grid, *const Square, *const Entry, *const c_void);
type HashFn = unsafe extern "C-unwind" fn(*const Square, usize) -> u64;
type FindFn = unsafe extern "C-unwind" fn(*mut Squares, *const Square, u64) -> *mut Node;
type PushFn = unsafe extern "C-unwind" fn(*mut Parts, *const Entry, *const c_void);
type MarkFn = unsafe extern "C-unwind" fn(*mut c_void, *mut Marked, *const Square) -> *mut Marked;

struct Game {
    add: AddFn,
    hash: HashFn,
    find: FindFn,
    push: PushFn,
    mark: MarkFn,
}

struct Hook {
    game: Game,
    mode: LeverMode,
}

// Set once, before the call reaches the detour.
static HOOK: OnceLock<Hook> = OnceLock::new();

/// Retargets the call that adds a part to a square to the detour, which `_pinned` keeps loaded for good. `mode` is on
/// or check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no thread runs the call yet (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &CellSearchSites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let add = address(sites.add.rva)?;
    let add_call = address(sites.add_call.rva)?;
    // SAFETY: the functions discovery found by their reference bodies, each with the type named.
    let game = unsafe {
        Game {
            add: mem::transmute::<usize, AddFn>(add),
            hash: mem::transmute::<usize, HashFn>(address(sites.hash.rva)?),
            find: mem::transmute::<usize, FindFn>(address(sites.find.rva)?),
            push: mem::transmute::<usize, PushFn>(address(sites.push.rva)?),
            mark: mem::transmute::<usize, MarkFn>(address(sites.mark.rva)?),
        }
    };
    HOOK.set(Hook { game, mode })
        .map_err(|_| InstallError::AlreadyInstalled)?;
    let detour: AddFn = add_detour;
    // SAFETY: the caller's contract. The detour takes the function's arguments.
    unsafe { call::retarget(add_call as *mut u8, add, detour as usize) }
        .map_err(InstallError::at("the call that adds a part to a square"))
}

// # Safety
// Called where the game adds a part to a square, with that call's arguments.
unsafe extern "C-unwind" fn add_detour(
    grid: *mut Grid,
    square: *const Square,
    part: *const Entry,
    bounds: *const c_void,
) {
    // Set before the call was retargeted.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    let mode = speed_up::lever(hook.mode);
    // SAFETY: the game's own arguments.
    unsafe {
        enter(
            &hook.game,
            mode,
            &stats::CELL_SEARCH,
            (grid, square, part, bounds),
        );
    }
}

/// Adds a part to a square unless it is already there.
///
/// # Safety
/// The game's arguments for `add`, on the thread that adds the part.
unsafe fn enter(
    game: &Game,
    mode: LeverMode,
    counters: &CellSearchCounters,
    (grid, square, part, bounds): (*mut Grid, *const Square, *const Entry, *const c_void),
) {
    // SAFETY: the caller's contract.
    let by_game = move || unsafe { (game.add)(grid, square, part, bounds) };
    if mode == LeverMode::Off {
        return by_game();
    }
    // SAFETY: as above. The game's function starts with the same two calls, and neither changes the map.
    let node = unsafe {
        let squares = &raw mut (*grid).squares;
        let node = (game.find)(squares, square, (game.hash)(square, size_of::<Square>()));
        if node == (*squares).end {
            return by_game();
        }
        node
    };
    // SAFETY: a node in the map, whose list only this thread uses while it adds a part.
    let parts = unsafe { &raw mut (*node).parts };
    // SAFETY: as above. The borrow ends before the list grows.
    let (there, before) = unsafe {
        let entries = entries(parts);
        (holds(entries, part.read_unaligned()), entries.len())
    };
    counters.searches.bump();
    counters.entries.add(before as u64);
    if mode == LeverMode::Check {
        by_game();
        // SAFETY: as above: a node does not move while it is in the map.
        let after = unsafe { entries(parts) };
        // SAFETY: the game's own argument.
        let part = unsafe { part.read_unaligned() };
        let entered = after.len() == before + 1
            && after
                .last()
                .is_some_and(|last| (last ^ part) & COMPARED == 0);
        let same = if there {
            after.len() == before
        } else {
            entered
        };
        if !same {
            counters.differed.bump();
        } else {
            counters.equal.bump();
        }
    } else if !there {
        let mut marked = Marked([0; 16]);
        // SAFETY: these are the calls the game's function makes when its search finds nothing, with the same arguments.
        unsafe {
            (game.push)(parts, part, bounds);
            (game.mark)(grid.byte_add(CHANGED).cast(), &raw mut marked, square);
        }
    }
}

/// A square's entries.
///
/// # Safety
/// `parts` is a square's live list, and nothing changes it while the slice is used.
unsafe fn entries<'a>(parts: *const Parts) -> &'a [Entry] {
    // SAFETY: the caller's contract: the two ends of a vector's elements, or two null pointers.
    unsafe {
        let Parts { first, last } = parts.read();
        if first.is_null() {
            return &[];
        }
        slice::from_raw_parts(first, last.offset_from_unsigned(first))
    }
}

/// Whether the list holds the part. The padding is ignored, as in the game's own search.
fn holds(entries: &[Entry], part: Entry) -> bool {
    // SAFETY: every x86-64 processor has SSE2.
    let same = |pair: &[Entry; 2]| unsafe {
        let pair = _mm_loadu_si128(pair.as_ptr().cast::<__m128i>());
        let compared = _mm_and_si128(pair, _mm_set1_epi64x(COMPARED as i64));
        _mm_cmpeq_epi32(compared, _mm_set1_epi64x((part & COMPARED) as i64))
    };
    // An entry matches when both of its halves do.
    // SAFETY: as above.
    let whole = |halves: __m128i| unsafe { _mm_movemask_ps(_mm_castsi128_ps(halves)) };
    let (fours, rest) = entries.as_chunks::<STEP>();
    fours.iter().any(|[a, b, c, d]| {
        let halves = whole(same(&[*a, *b])) | whole(same(&[*c, *d])) << 4;
        halves & halves >> 1 & 0b0101_0101 != 0
    }) || rest.iter().any(|entry| (entry ^ part) & COMPARED == 0)
}
