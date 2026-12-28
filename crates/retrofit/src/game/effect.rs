//! The fields the levers read of a game effect: a light, a flame, a sound.

use std::mem::offset_of;

/// A position and a rotation, as bits for exact comparison.
pub type Place = [u32; 7];

#[repr(C)]
pub struct Effect {
    _before: [u8; 0x18],
    /// What the effect is attached to, or -1 if it is given its place directly.
    pub fixed_to: i32,
    _between: [u8; 0x44 - 0x1c],
    pub place: Place,
    _then: [u8; 0xe8 - 0x60],
    /// The begin and end pointers of the instances' flags, one byte each.
    pub first: *const u8,
    pub last: *const u8,
    _after: [u8; 0x130 - 0xf8],
    pub state: u8,
}

/// The bit in an effect's state after which it accepts no place, and the game leaves all its instances alone.
pub const GONE: u8 = 0x80;

/// The bit in an instance's flags that marks it as ended. The game's own writes skip such an instance.
pub const ENDED: u8 = 4;

const _: () = {
    assert!(offset_of!(Effect, fixed_to) == 0x18);
    assert!(offset_of!(Effect, place) == 0x44);
    assert!(offset_of!(Effect, first) == 0xe8);
    assert!(offset_of!(Effect, last) == 0xf0);
    assert!(offset_of!(Effect, state) == 0x130);
};

#[cfg(test)]
impl Effect {
    /// An effect with no instances that takes its place directly and has not been given one.
    pub fn untold() -> Self {
        Self {
            _before: [0; _],
            fixed_to: -1,
            _between: [0; _],
            place: [0; 7],
            _then: [0; _],
            first: std::ptr::null(),
            last: std::ptr::null(),
            _after: [0; _],
            state: 0,
        }
    }
}
