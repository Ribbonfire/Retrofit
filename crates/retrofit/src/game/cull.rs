//! The data the game's cull of a creation's parts reads and writes.
//!
//! For each view (the camera, a shadow map) the cull walks the groups of parts in sight and lists the visible parts.
//! Two kinds of group have a sphere and a box per part. They lie in two arrays of the same renderer and fill two
//! separate lists; which parts of a creation go into which kind is not known. The digests of the two cull functions pin
//! every offset here.

use std::mem;
use std::ptr;
use std::slice;
use std::sync::atomic::{AtomicU32, Ordering};

/// A view's six planes: a normal pointing inwards, then the distance.
pub type Planes = [[f32; 4]; 6];
/// A part's centre, then the lowest signed distance from a plane at which the part can still be in view.
pub type Sphere = [f32; 4];
/// A part's low corner, then its high corner.
pub type Bounds = [f32; 6];

/// The arguments of one cull function.
#[repr(C)]
pub struct Job {
    pub renderer: *const *const Renderer,
    pub in_sight: *const GroupList,
    pub views: *const Views,
}

/// A task of the cull as the scheduler passes it to its function, with the job embedded.
#[repr(C)]
pub struct Task {
    _before: [u8; 0x28],
    pub job: Job,
}

#[repr(C)]
pub struct Renderer {
    _before: [u8; 0x78],
    pub wide: *const WideGroup,
    _between: usize,
    pub narrow: *const NarrowGroup,
    _after: [u8; 0x5c],
    pub wide_parts: u32,
    _points: u32,
    pub narrow_parts: u32,
}

/// The groups in sight, as indices into the renderer's groups.
#[repr(C)]
pub struct GroupList {
    pub groups: *const u32,
    pub len: u32,
    pub room: u32,
}

/// One view of one group in sight. The planes are in the group's own space.
#[repr(C)]
pub struct View {
    pub planes: Planes,
    _after: [u8; 0x164],
}

/// The views, one per entry of the `GroupList`, and the lists of visible parts.
#[repr(C)]
pub struct Views {
    pub views: *const View,
    _between: [u8; 0x28],
    pub wide: Found<u64>,
    pub narrow: Found<u32>,
}

/// A list of visible parts, with room for every part the renderer holds.
#[repr(C)]
pub struct Found<T> {
    pub parts: *mut T,
    pub len: AtomicU32,
    pub room: u32,
}

#[repr(C)]
pub struct WideGroup {
    pub parts: u32,
    _between: [u8; 0x24],
    pub spheres: *const Sphere,
    pub bounds: *const Bounds,
    _after: [u8; 0x60],
}

#[repr(C)]
pub struct NarrowGroup {
    pub parts: u32,
    _between: [u8; 0x1c],
    pub spheres: *const Sphere,
    pub bounds: *const Bounds,
    _after: usize,
}

const _: () = assert!(mem::offset_of!(Task, job) == 0x28);
const _: () = assert!(mem::offset_of!(Renderer, wide) == 0x78);
const _: () = assert!(mem::offset_of!(Renderer, narrow) == 0x88);
const _: () = assert!(mem::offset_of!(Renderer, wide_parts) == 0xec);
const _: () = assert!(mem::offset_of!(Renderer, narrow_parts) == 0xf4);
const _: () = assert!(size_of::<View>() == 0x1c4);
const _: () = assert!(mem::offset_of!(Views, wide) == 0x30);
const _: () = assert!(mem::offset_of!(Views, narrow) == 0x40);
const _: () = assert!(mem::offset_of!(Found<u64>, room) == 0xc);
const _: () = assert!(mem::offset_of!(WideGroup, spheres) == 0x28);
const _: () = assert!(size_of::<WideGroup>() == 0x98);
const _: () = assert!(mem::offset_of!(NarrowGroup, spheres) == 0x20);
const _: () = assert!(size_of::<NarrowGroup>() == 0x38);

/// A kind of group: where its parts are, and how the game encodes a visible part.
pub trait Group: Sized {
    type Part: Copy + PartialEq;

    /// How many parts of this kind the renderer holds, and its groups.
    fn of(renderer: &Renderer) -> (u32, *const Self);
    fn found(views: &Views) -> &Found<Self::Part>;
    /// The number of parts in the group, their spheres and their boxes.
    fn parts(&self) -> (u32, *const Sphere, *const Bounds);
    /// The list entry for a part, from its index in the group, the group, and the `GroupList` entry it was seen
    /// through.
    fn name(part: u32, group: u32, entry: u32) -> Self::Part;
}

// The part's index in the low 18 bits, the group's above it.
fn part_of_group(part: u32, group: u32) -> u32 {
    part & 0x3_ffff | group << 18
}

impl Group for WideGroup {
    type Part = u64;

    fn of(renderer: &Renderer) -> (u32, *const Self) {
        (renderer.wide_parts, renderer.wide)
    }

    fn found(views: &Views) -> &Found<u64> {
        &views.wide
    }

    fn parts(&self) -> (u32, *const Sphere, *const Bounds) {
        (self.parts, self.spheres, self.bounds)
    }

    fn name(part: u32, group: u32, entry: u32) -> u64 {
        u64::from(part_of_group(part, group)) | u64::from(entry) << 32
    }
}

impl Group for NarrowGroup {
    type Part = u32;

    fn of(renderer: &Renderer) -> (u32, *const Self) {
        (renderer.narrow_parts, renderer.narrow)
    }

    fn found(views: &Views) -> &Found<u32> {
        &views.narrow
    }

    fn parts(&self) -> (u32, *const Sphere, *const Bounds) {
        (self.parts, self.spheres, self.bounds)
    }

    fn name(part: u32, group: u32, _entry: u32) -> u32 {
        part_of_group(part, group)
    }
}

impl GroupList {
    /// # Safety
    /// The list is the game's, and does not change while the slice is used.
    pub unsafe fn entries(&self) -> &[u32] {
        // The game keeps counting past the room but does not store those entries.
        let len = self.len.min(self.room) as usize;
        if len == 0 {
            return &[];
        }
        // SAFETY: the caller's contract.
        unsafe { slice::from_raw_parts(self.groups, len) }
    }
}

impl<T: Copy> Found<T> {
    /// Appends `parts`, dropping what does not fit. The game sizes the list for every part there is.
    ///
    /// # Safety
    /// `self.parts` points at `self.room` elements, and everyone who appends to the list reserves places through `len`.
    pub unsafe fn append(&self, parts: &[T]) {
        let first = self.len.fetch_add(parts.len() as u32, Ordering::Relaxed);
        let room = self.room.saturating_sub(first) as usize;
        let fits = parts.len().min(room);
        // SAFETY: the places were reserved above, and all lie inside the list.
        unsafe {
            ptr::copy_nonoverlapping(
                parts.as_ptr(),
                self.parts.wrapping_add(first as usize),
                fits,
            )
        };
    }

    /// The parts appended since the list held `from` of them.
    ///
    /// # Safety
    /// As for `append`, and nothing appends to the list while the slice is used.
    pub unsafe fn since(&self, from: u32) -> &[T] {
        let len = self.len.load(Ordering::Relaxed).min(self.room);
        if from >= len {
            return &[];
        }
        // SAFETY: the caller's contract. The places up to `len` are written.
        unsafe { slice::from_raw_parts(self.parts.add(from as usize), (len - from) as usize) }
    }
}
