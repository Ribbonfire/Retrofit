//! A hash index for the world's body lookup by id.
//!
//! The game keeps its bodies as 24-byte entries {id, object, control block} in a span at world+0xd8..+0xe0 and finds
//! one by scanning the span for the first entry with the id. Water calls the lookup for every buoyancy impulse it
//! queues, once per body in the water, so a tick in water costs bodies squared. Measured on 48 copies of one large
//! creation (1824 bodies): the scan alone took about 18 ms of summed core time per tick, and answering from a map gave
//! 1.41x the tick rate at rest and 1.36x with the creations moving.
//!
//! The lookup's entry jumps to `lookup`, which keeps a map from id to the index of the first entry with it on each
//! calling thread. A thread rebuilds its map when the world or the span's ends differ from the ones it was built for.
//! An answer from the map is used only while the entry at that index still holds the id; otherwise the game's scan
//! answers, and a map that lacked an id the scan found is rebuilt. An id that appeared twice in the span when the map
//! was built is always answered by the scan until a rebuild finds it once. So an answer can differ from the game's
//! only if, with the span's ends unchanged, an entry before the indexed one took its id, written in place or moved
//! there. The game gives each body a unique id (no exception was found in check-mode runs); check mode counts the
//! answers the map would have got wrong. A found entry's control block gets the same atomic use-count increment the
//! game's code gives it, and the result is {object, control block}, or {0, 0} when no entry has the id.
//!
//! The span is read the way the game reads it, without a lock. That it does not change during a lookup is inferred
//! from the game itself scanning it from the physics threads; a rebuild reads the whole span where the game's scan
//! stops at the first match. Discovery accepts the lookup only with the reference's whole body, so the span offsets
//! and entry layout used here are the ones it reads. Check mode answers with the game's scan and counts the lookups
//! where the map pointed at a different entry.
//!
//! Nothing here logs. Each thread keeps its counts with its map and adds them to the shared counters every
//! `FLUSH_EVERY` lookups.

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::Entry as Slot;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI32, Ordering};

use crate::config::LeverMode;
use crate::game::build::BodyIndexSites;
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::code;
use crate::patch::keep::call_keeping_registers;
use crate::speed_up;
use crate::stats::{self, BodyIndexCounters};

#[cfg(test)]
mod tests;

const FLUSH_EVERY: u32 = 4096;
/// The world's entry span as the lookup reads it: begin and end pointers.
const SPAN_BEGIN: usize = 0xd8;
const SPAN_END: usize = 0xe0;
/// The control block's use count, which the lookup increments for the result it returns.
const USE_COUNT: usize = 8;

/// One entry of the world's span.
#[repr(C)]
pub(super) struct Entry {
    pub id: i32,
    pub object: usize,
    pub control: usize,
}

const _: () = assert!(size_of::<Entry>() == 0x18);

/// The lookup's signature: the world, the 16-byte result {object, control block} and the id; returns the result.
type LookupFn = unsafe extern "C" fn(usize, *mut [usize; 2], i32) -> *mut [usize; 2];

static MODE: OnceLock<LeverMode> = OnceLock::new();

/// A multiplicative hash. The keys are ids, so SipHash's flooding protection buys nothing on this path.
#[derive(Default)]
pub(super) struct IdHasher(u64);

const GOLDEN: u64 = 0x9e37_79b9_7f4a_7c15;

impl Hasher for IdHasher {
    /// Folds the product's high half into the low bits the map takes its bucket from, so ids that differ only in high
    /// bits still spread.
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0.rotate_left(8) ^ u64::from(*byte)).wrapping_mul(GOLDEN);
        }
    }

    fn write_i32(&mut self, id: i32) {
        self.0 = u64::from(id.cast_unsigned()).wrapping_mul(GOLDEN);
    }
}

/// The world's entry span as one lookup found it.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Span {
    pub world: usize,
    pub begin: usize,
    pub end: usize,
}

impl Span {
    /// # Safety
    /// `world` is the game's live world.
    unsafe fn of(world: usize) -> Self {
        // SAFETY: the caller's contract; these are the two pointers the game's lookup reads.
        let (begin, end) = unsafe {
            (
                *((world + SPAN_BEGIN) as *const usize),
                *((world + SPAN_END) as *const usize),
            )
        };
        Self { world, begin, end }
    }

    fn len(self) -> usize {
        (self.end - self.begin) / size_of::<Entry>()
    }

    /// # Safety
    /// The span is live and `at < len()`.
    unsafe fn entry<'a>(self, at: usize) -> &'a Entry {
        // SAFETY: the caller's contract.
        unsafe { &*((self.begin + at * size_of::<Entry>()) as *const Entry) }
    }

    /// The game's answer: the first entry with the id.
    ///
    /// # Safety
    /// The span is live.
    unsafe fn scan(self, id: i32) -> Option<usize> {
        // SAFETY: the caller's contract; every index is below the length.
        (0..self.len()).find(|&at| unsafe { self.entry(at) }.id == id)
    }
}

/// Lookups counted on this thread and not yet added to the shared counters.
#[derive(Clone, Copy, Default)]
pub(super) struct Tally {
    indexed: u32,
    scanned: u32,
    rebuilt: u32,
    differed: u32,
}

type IdMap<V> = HashMap<i32, V, BuildHasherDefault<IdHasher>>;

/// One thread's map from id to the index of its first entry, and the span it was built over.
#[derive(Default)]
pub(super) struct Index {
    built_over: Span,
    first: IdMap<usize>,
    /// Ids that appeared twice in the span when the map was built; the scan answers them until a rebuild finds them
    /// once.
    repeated: IdMap<()>,
    tally: Tally,
}

impl Index {
    /// # Safety
    /// The span is live.
    unsafe fn rebuild(&mut self, span: Span) {
        self.built_over = span;
        self.first.clear();
        self.repeated.clear();
        for at in 0..span.len() {
            // SAFETY: the caller's contract; `at` is below the length.
            let id = unsafe { span.entry(at) }.id;
            match self.first.entry(id) {
                Slot::Vacant(slot) => {
                    slot.insert(at);
                }
                Slot::Occupied(_) => {
                    self.repeated.insert(id, ());
                }
            }
        }
        self.tally.rebuilt += 1;
    }

    fn is_repeated(&self, id: i32) -> bool {
        !self.repeated.is_empty() && self.repeated.contains_key(&id)
    }

    /// The map's answer, used only while the entry at its index still holds the id.
    ///
    /// # Safety
    /// The span is live and the one the map was built over.
    unsafe fn mapped(&self, span: Span, id: i32) -> Option<usize> {
        if self.is_repeated(id) {
            return None;
        }
        let at = *self.first.get(&id)?;
        // SAFETY: the caller's contract; `at` is checked against the length first.
        (at < span.len() && unsafe { span.entry(at) }.id == id).then_some(at)
    }
}

thread_local! {
    static INDEX: RefCell<Index> = RefCell::new(Index::default());
}

/// The index as one lookup sees it, with its mode and counters passed in so tests can use their own.
pub(super) struct Lookup<'a> {
    pub mode: LeverMode,
    pub counters: &'a BodyIndexCounters,
    pub flush_every: u32,
}

impl Lookup<'_> {
    /// The index of the entry the lookup answers with, which is the game's own answer.
    ///
    /// # Safety
    /// `span` is the game's live span.
    pub unsafe fn find(&self, index: &mut Index, span: Span, id: i32) -> Option<usize> {
        if index.built_over != span {
            // SAFETY: the caller's contract.
            unsafe { index.rebuild(span) };
        }
        // SAFETY: the caller's contract; the map was built over this span.
        let mapped = unsafe { index.mapped(span, id) };
        let answer = match mapped {
            Some(at) if self.mode != LeverMode::Check => {
                index.tally.indexed += 1;
                Some(at)
            }
            _ => {
                // SAFETY: the caller's contract.
                let scanned = unsafe { span.scan(id) };
                match mapped {
                    Some(at) => {
                        index.tally.indexed += 1;
                        if scanned != Some(at) {
                            index.tally.differed += 1;
                        }
                    }
                    None => {
                        index.tally.scanned += 1;
                        if scanned.is_some() && !index.is_repeated(id) {
                            // SAFETY: the caller's contract.
                            unsafe { index.rebuild(span) };
                        }
                    }
                }
                scanned
            }
        };
        self.flush_if_due(&mut index.tally);
        answer
    }

    fn flush_if_due(&self, tally: &mut Tally) {
        if tally.indexed + tally.scanned >= self.flush_every {
            self.counters.indexed.add(u64::from(tally.indexed));
            self.counters.scanned.add(u64::from(tally.scanned));
            self.counters.rebuilt.add(u64::from(tally.rebuilt));
            self.counters.differed.add(u64::from(tally.differed));
            *tally = Tally::default();
        }
    }

    /// The whole lookup on this thread's map: writes the result the game's lookup would write.
    ///
    /// # Safety
    /// The game's arguments: its live world and a 16-byte result.
    pub unsafe fn answer(&self, world: usize, result: *mut [usize; 2], id: i32) {
        // SAFETY: the caller's contract.
        let span = unsafe { Span::of(world) };
        let found = if self.mode == LeverMode::Off {
            // Startup installs nothing when the lever is off, so it was switched off at runtime by the speed-up
            // switch or the kill switch: the game's own scan, uncounted. The maps are kept; every answer from one is
            // checked against its entry anyway.
            // SAFETY: the game's live span.
            unsafe { span.scan(id) }
        } else {
            INDEX
                // SAFETY: the game's live span.
                .try_with(|index| unsafe { self.find(&mut index.borrow_mut(), span, id) })
                // SAFETY: as above. A thread whose map was already dropped (it is exiting) scans.
                .unwrap_or_else(|_| unsafe { span.scan(id) })
        };
        let pair = match found {
            Some(at) => {
                // SAFETY: an index from the scan or the checked map, below the length.
                let entry = unsafe { span.entry(at) };
                if entry.control != 0 {
                    // SAFETY: the control block's use count, which the game's lookup also increments atomically.
                    unsafe { AtomicI32::from_ptr((entry.control + USE_COUNT) as *mut i32) }
                        .fetch_add(1, Ordering::Relaxed);
                }
                [entry.object, entry.control]
            }
            None => [0, 0],
        };
        // SAFETY: the caller's contract.
        unsafe { result.write(pair) };
    }
}

/// Redirects the lookup's entry to the index; `_pinned` keeps it loaded for good. `mode` is on or check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no world runs yet, so no thread runs the lookup
/// while its entry is written (`code::write_jump`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &BodyIndexSites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let entry = image
        .address(sites.lookup.rva)
        .ok_or(InstallError::OutsideImage)?;
    MODE.set(mode).map_err(|_| InstallError::AlreadyInstalled)?;
    let target: LookupFn = lookup_entry;
    // SAFETY: the caller's contract. Discovery read these 16 bytes: four whole instructions that none of the lookup's
    // own jumps land in, and the jump leaves the rest of the body unreachable.
    unsafe { code::write_jump(entry.cast_mut(), &sites.lookup.bytes, target as usize) }
        .map_err(InstallError::at("the body lookup's entry"))
}

// The game's own lookup (0x7a8530) leaves some volatile registers alone (rdx, r8, r11 and xmm0-xmm5, as its digest
// pins), and its callers may rely on that, so the entry preserves every register except rax.
//
// # Safety
// Reached by the jump at the lookup's entry, with its arguments (rcx = world, rdx = result, r8d = id) and its
// caller's return address on the stack.
#[unsafe(naked)]
unsafe extern "C" fn lookup_entry(
    _world: usize,
    _result: *mut [usize; 2],
    _id: i32,
) -> *mut [usize; 2] {
    call_keeping_registers!(lookup_entry => lookup)
}

// # Safety
// Entered from `lookup_entry` with the game's arguments.
unsafe extern "C" fn lookup(world: usize, result: *mut [usize; 2], id: i32) -> *mut [usize; 2] {
    // The jump is written only after MODE is set; without a mode there is no way to answer.
    let mode = speed_up::lever(*MODE.get().unwrap_or_else(|| std::process::abort()));
    let lookup = Lookup {
        mode,
        counters: &stats::BODY_INDEX,
        flush_every: FLUSH_EVERY,
    };
    // SAFETY: the game's own arguments.
    unsafe { lookup.answer(world, result, id) };
    result
}
