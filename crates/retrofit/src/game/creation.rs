//! The parts of a creation the levers read: a body, its shapes, and the record that says what part a shape is.

use std::ffi::c_void;

/// `std::shared_ptr`.
#[repr(C)]
pub struct Shared<T> {
    pub object: *mut T,
    pub count: *mut c_void,
}

// Not derived: a derive would require `T` to be `Copy` too, and only the pointers are copied.
impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Shared<T> {}

/// A rigid piece of a creation: the shapes with no joint between them.
#[repr(C)]
pub struct Body {
    _before: [u8; 0x84],
    /// Bit 7 is set for a body that stays in place.
    pub flags: u8,
    _between: [u8; 0xcb],
    /// The begin and end pointers of the `std::vector` of shapes.
    pub first: *const Shared<Shape>,
    pub end: *const Shared<Shape>,
}

impl Body {
    pub const fn empty(flags: u8) -> Self {
        Self {
            _before: [0; 0x84],
            flags,
            _between: [0; 0xcb],
            first: std::ptr::null(),
            end: std::ptr::null(),
        }
    }

    /// # Safety
    /// `first` and `end` are those of a vector that does not change while the slice is held.
    pub unsafe fn shapes(&self) -> &[Shared<Shape>] {
        if self.first.is_null() {
            return &[];
        }
        // SAFETY: the caller's contract.
        unsafe { std::slice::from_raw_parts(self.first, self.end.offset_from_unsigned(self.first)) }
    }
}

/// One part, or one box of blocks.
#[repr(C)]
pub struct Shape {
    _before: [u8; 0x30],
    /// The block in the body at which its box starts.
    pub corner: [i32; 3],
    /// The directions of the box's third and first side in the body: one block along one axis.
    pub third: [i32; 3],
    pub first: [i32; 3],
    pub part: *const Part,
    _after: [u8; 0x20],
    /// The body the shape is in, null while it is in none.
    pub body: Shared<Body>,
}

/// What part a shape is. Every shape has its own record, and shapes of one kind have the same `kind` in theirs.
#[repr(C)]
pub struct Part {
    _before: [u8; 0x10],
    pub kind: Kind,
    _between: [u8; 0x10],
    /// The middle of the part, measured from its corner. Kept as bits for exact comparison.
    pub middle: [u32; 3],
    _then: u32,
    /// The sides of its box in blocks, before rotation.
    pub sides: [i32; 3],
}

/// The uuid of a part in the game's part lists.
pub type Kind = [u64; 2];

/// The game's function for a shape's flags. Writes them through the pointer and returns it. The flags depend only on
/// the shape's body and kind.
pub type ShapeFlagsFn = unsafe extern "C-unwind" fn(*const Shape, *mut u8) -> *const u8;

#[cfg(test)]
mod tests {
    use std::mem::offset_of;

    use super::*;

    #[test]
    fn the_layouts_are_the_game_s() {
        assert_eq!(offset_of!(Body, flags), 0x84);
        assert_eq!(offset_of!(Body, first), 0x150);
        assert_eq!(offset_of!(Body, end), 0x158);
        assert_eq!(offset_of!(Shape, corner), 0x30);
        assert_eq!(offset_of!(Shape, third), 0x3c);
        assert_eq!(offset_of!(Shape, first), 0x48);
        assert_eq!(offset_of!(Shape, part), 0x58);
        assert_eq!(offset_of!(Shape, body), 0x80);
        assert_eq!(offset_of!(Part, kind), 0x10);
        assert_eq!(offset_of!(Part, middle), 0x30);
        assert_eq!(offset_of!(Part, sides), 0x40);
        assert_eq!(size_of::<Shared<Shape>>(), 16);
    }
}
