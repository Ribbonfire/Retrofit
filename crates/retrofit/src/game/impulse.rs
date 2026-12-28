//! The impulses a world's physics applies at its next step, and the queues they wait in.

use std::mem::offset_of;

use super::bullet::shape::{Aligned, Matrix};

/// Offsets of the three queues in a world's physics.
pub const SENT: usize = 0x200;
pub const HELD: usize = 0x278;
pub const QUEUED: usize = 0x2f0;

/// One impulse, in a deque block of its own. The game copies the fields and leaves the padding.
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

const _: () = {
    assert!(size_of::<Impulse>() == 0x80);
    assert!(offset_of!(Impulse, force) == 0x10);
    assert!(offset_of!(Impulse, arm) == 0x20);
    assert!(offset_of!(Impulse, place) == 0x30);
    assert!(offset_of!(Impulse, flag) == 0x70);
};

impl Impulse {
    /// The bits of every field, without the padding, for an exact comparison.
    pub fn bits(&self) -> (i32, [[u32; 4]; 6], u8) {
        let [x, y, z, at] = self.place;
        let vectors = [self.force.0, self.arm.0, x, y, z, at];
        (
            self.body,
            vectors.map(|vector| vector.map(f32::to_bits)),
            self.flag,
        )
    }
}
