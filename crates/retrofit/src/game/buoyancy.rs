//! What the game's buoyancy loop reads and where it queues its impulses. The digests of the loop and of the functions
//! it calls pin every offset here.

use std::arch::asm;
use std::mem;

/// A 4 by 4 matrix, a row for each axis and the last for the position.
pub type Matrix = [[f32; 4]; 4];
pub type Rotation = [f32; 4];

/// A water area of the game.
#[repr(C)]
pub struct Water {
    _before: [u8; 0x60],
    pub ghost: *const Ghost,
    _between: [u8; 0x2b9],
    /// Flags for what the area reports besides the bodies in it: their shapes, harvestables and characters. All 0 when
    /// it reports bodies alone.
    pub names: [u8; 3],
    _more: [u8; 8],
    /// The kind of liquid.
    pub kind: u8,
}

/// Finds a water by its number; null if there is none.
pub type FindWaterFn = unsafe extern "C-unwind" fn(usize, u32, bool) -> *const Water;

/// The kind of liquid in which a part's density counts as at least `LEAST_DENSITY`.
pub const DENSE: u8 = 3;
pub const LEAST_DENSITY: i32 = 7;

/// The physics object of a water: where it is and its shape.
#[repr(C)]
pub struct Ghost {
    _before: [u8; 0x10],
    pub transform: Matrix,
    _between: [u8; 0x80],
    pub shape: *const *const ShapeTable,
}

/// A vector as Bullet keeps it.
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
pub struct Aligned<T>(pub T);

/// btCollisionShape's vtable, up to getAabb.
#[repr(C)]
pub struct ShapeTable {
    _first: usize,
    pub bounds: unsafe extern "C-unwind" fn(
        *const *const ShapeTable,
        *const Aligned<Matrix>,
        *mut Aligned<[f32; 4]>,
        *mut Aligned<[f32; 4]>,
    ),
}

#[cfg(test)]
impl Water {
    pub fn of(ghost: *const Ghost) -> Self {
        Self {
            _before: [0; 0x60],
            ghost,
            _between: [0; 0x2b9],
            names: [0; 3],
            _more: [0; 8],
            kind: 0,
        }
    }
}

#[cfg(test)]
impl ShapeTable {
    pub fn of(
        bounds: unsafe extern "C-unwind" fn(
            *const *const ShapeTable,
            *const Aligned<Matrix>,
            *mut Aligned<[f32; 4]>,
            *mut Aligned<[f32; 4]>,
        ),
    ) -> Self {
        Self { _first: 0, bounds }
    }
}

/// One of a creation's bodies.
#[repr(C)]
pub struct Body {
    pub table: *const BodyTable,
    _before: [u8; 0x18],
    pub id: i32,
    _between: [u8; 0x10],
    pub world: u16,
    _after: [u8; 0x11a],
    pub parts: *const PartPointer,
    pub parts_end: *const PartPointer,
}

/// The body's vtable up to `fixed`, which returns whether the body never moves.
#[repr(C)]
pub struct BodyTable {
    _before: [usize; 27],
    pub fixed: unsafe extern "C-unwind" fn(*const Body) -> bool,
}

#[cfg(test)]
impl BodyTable {
    pub const fn of(fixed: unsafe extern "C-unwind" fn(*const Body) -> bool) -> Self {
        Self {
            _before: [0; 27],
            fixed,
        }
    }
}

/// The game's shared pointer to a part.
#[repr(C)]
pub struct PartPointer {
    pub part: *const Part,
    _count: usize,
}

#[cfg(test)]
impl PartPointer {
    pub fn to(part: &Part) -> Self {
        Self { part, _count: 0 }
    }
}

#[repr(C)]
pub struct Part {
    _before: [u8; 0x30],
    /// Position, then the z and x axes, in blocks.
    pub place: [i32; 9],
    _between: u32,
    pub shape: *const Shape,
    _after: [u8; 0x61],
    pub flags: u8,
}

/// The part flag the game clears once the part is in water.
pub const DRY: u8 = 2;

/// Data shared by all parts of one kind and size.
#[repr(C, align(16))]
pub struct Shape {
    _before: [u8; 0x10],
    /// The kind's id.
    pub kind: [u8; 0x10],
    _between: u64,
    pub friction: f32,
    _padding: u32,
    pub centre: [f32; 3],
    _more: u32,
    /// In blocks.
    pub size: [i32; 3],
}

/// The rigid body in the physics.
#[repr(C)]
pub struct Rigid {
    _before: [u8; 0x10],
    pub place: *const RigidPlace,
    _between: [u8; 0x318],
    pub velocity: [f32; 3],
    _padding: u32,
    pub spin: [f32; 3],
}

#[repr(C)]
pub struct RigidPlace {
    _before: [u8; 0x40],
    pub origin: [f32; 3],
}

/// A world, up to its physics, which holds the impulse queues.
#[repr(C)]
pub struct World {
    _before: [u8; 0x468],
    pub physics: usize,
}

/// One impulse, as the push into a queue reads it.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct Impulse {
    pub body: i32,
    pub force: Aligned<[f32; 4]>,
    /// From the body's origin.
    pub arm: Aligned<[f32; 4]>,
    pub place: Matrix,
    pub flag: u8,
}

/// How dense each kind of part is: an MSVC hash map from the kind's id, as far as a look into it goes.
#[repr(C)]
pub struct Densities {
    _before: [u8; 0x48],
    end: *const Density,
    _between: u64,
    buckets: *const [*const Density; 2],
    _more: [u8; 0x10],
    mask: usize,
}

#[repr(C)]
struct Density {
    _next: *const Density,
    previous: *const Density,
    kind: [u8; 0x10],
    _between: [u8; 0x4c],
    density: i32,
}

impl Densities {
    /// The density of `kind`, or 0 if the map does not have it.
    ///
    /// # Safety
    /// `self` is the game's live map, and nothing changes it during the call.
    pub unsafe fn of(&self, kind: &[u8; 0x10]) -> i32 {
        let hash = kind.iter().fold(0_u64, |hash, &byte| {
            let mixed = (hash >> 2)
                .wrapping_add(hash << 6)
                .wrapping_add(0x9e37_79b9)
                .wrapping_add(u64::from(byte));
            hash ^ mixed
        });
        // SAFETY: the mask keeps the index inside the bucket array. A bucket's nodes lie between its first and its
        // last, and an empty bucket's last is the map's end.
        unsafe {
            let [first, last] = *self.buckets.add(hash as usize & self.mask);
            if last == self.end {
                return 0;
            }
            let mut node = last;
            loop {
                if (*node).kind == *kind {
                    return (*node).density;
                }
                if node == first {
                    return 0;
                }
                node = (*node).previous;
            }
        }
    }
}

/// The offset, in a world's physics, of the queue this thread's impulses go into. `moment` is the phase of the tick the
/// thread is in; `None` for a phase in which it may not queue any.
pub fn queue_for(moment: u32) -> Option<usize> {
    match moment {
        1 | 6 | 7 => Some(0x200),
        8 => Some(0x2f0),
        _ => None,
    }
}

/// The phase of the tick this thread is in, from a thread-local variable of the exe.
///
/// # Safety
/// The thread runs the game's code. The variable is in the exe's own thread-local block, the first in the thread's
/// array.
pub unsafe fn moment() -> u32 {
    let blocks: *const *const u8;
    // SAFETY: on x86-64 Windows keeps the pointer to the thread's array of blocks at gs:[0x58]; the rest is the
    // caller's contract.
    unsafe {
        asm!("mov {}, gs:[0x58]", out(reg) blocks, options(nostack, preserves_flags, readonly));
        (*blocks).add(0x134).cast::<u32>().read()
    }
}

const _: () = assert!(mem::offset_of!(Water, ghost) == 0x60);
const _: () = assert!(mem::offset_of!(Water, names) == 0x321);
const _: () = assert!(mem::offset_of!(Water, kind) == 0x32c);
const _: () = assert!(mem::offset_of!(Ghost, transform) == 0x10);
const _: () = assert!(mem::offset_of!(Ghost, shape) == 0xd0);
const _: () = assert!(mem::offset_of!(ShapeTable, bounds) == 8);
const _: () = assert!(mem::offset_of!(Body, id) == 0x20);
const _: () = assert!(mem::offset_of!(Body, world) == 0x34);
const _: () = assert!(mem::offset_of!(Body, parts) == 0x150);
const _: () = assert!(mem::offset_of!(BodyTable, fixed) == 0xd8);
const _: () = assert!(size_of::<PartPointer>() == 0x10);
const _: () = assert!(mem::offset_of!(Part, place) == 0x30);
const _: () = assert!(mem::offset_of!(Part, shape) == 0x58);
const _: () = assert!(mem::offset_of!(Part, flags) == 0xc1);
const _: () = assert!(mem::offset_of!(Shape, kind) == 0x10);
const _: () = assert!(mem::offset_of!(Shape, friction) == 0x28);
const _: () = assert!(mem::offset_of!(Shape, centre) == 0x30);
const _: () = assert!(mem::offset_of!(Shape, size) == 0x40);
const _: () = assert!(mem::offset_of!(Rigid, place) == 0x10);
const _: () = assert!(mem::offset_of!(Rigid, velocity) == 0x330);
const _: () = assert!(mem::offset_of!(Rigid, spin) == 0x340);
const _: () = assert!(mem::offset_of!(RigidPlace, origin) == 0x40);
const _: () = assert!(mem::offset_of!(World, physics) == 0x468);
const _: () = assert!(size_of::<Impulse>() == 0x80);
const _: () = assert!(mem::offset_of!(Impulse, force) == 0x10);
const _: () = assert!(mem::offset_of!(Impulse, arm) == 0x20);
const _: () = assert!(mem::offset_of!(Impulse, place) == 0x30);
const _: () = assert!(mem::offset_of!(Impulse, flag) == 0x70);
const _: () = assert!(mem::offset_of!(Densities, end) == 0x48);
const _: () = assert!(mem::offset_of!(Densities, buckets) == 0x58);
const _: () = assert!(mem::offset_of!(Densities, mask) == 0x70);
const _: () = assert!(mem::offset_of!(Density, kind) == 0x10);
const _: () = assert!(mem::offset_of!(Density, density) == 0x6c);

#[cfg(test)]
mod tests {
    use std::ptr;

    use super::*;

    #[test]
    fn a_density_is_found_in_its_bucket_and_is_0_for_a_kind_that_is_not_there() {
        // One bucket, so every kind lands in it.
        let end = Box::new(node(0xff, 99));
        let mut first = Box::new(node(1, 10));
        let mut last = Box::new(node(2, 20));
        last.previous = &raw const *first;
        first.previous = &raw const *end;
        let bucket = [[&raw const *first, &raw const *last]];
        let mut map = Densities {
            _before: [0; 0x48],
            end: &raw const *end,
            _between: 0,
            buckets: bucket.as_ptr(),
            _more: [0; 0x10],
            mask: 0,
        };
        // SAFETY: a live map with one bucket.
        let of = |map: &Densities, kind| unsafe { map.of(&[kind; 0x10]) };
        assert_eq!([1, 2, 3].map(|kind| of(&map, kind)), [10, 20, 0]);
        let empty = [[&raw const *end; 2]];
        map.buckets = empty.as_ptr();
        assert_eq!(of(&map, 1), 0);
    }

    fn node(kind: u8, density: i32) -> Density {
        Density {
            _next: ptr::null(),
            previous: ptr::null(),
            kind: [kind; 0x10],
            _between: [0; 0x4c],
            density,
        }
    }
}
