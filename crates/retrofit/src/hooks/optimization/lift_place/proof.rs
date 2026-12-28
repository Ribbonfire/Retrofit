//! Compares the lever's box rotation and overlap test with the game's functions.

use std::ffi::c_int;
use std::sync::OnceLock;

use super::{PLACE, is_clear};

/// What `MeetFn` returns for boxes that overlap.
pub const OVERLAP: c_int = 2;

/// Tells how two boxes meet. Takes the sides and the corner of each.
pub type MeetFn = unsafe extern "C-unwind" fn(
    *const Turned,
    *const [i32; 3],
    *const Turned,
    *const [i32; 3],
) -> c_int;

/// The sides of a rotated box, in the game's layout.
#[repr(C)]
pub struct Turned {
    pub sides: [i32; 3],
    /// The faces something can be attached to. All six here, as in the box the game uses for the space above the lift.
    faces: u8,
    /// What is cut off the box: nothing here.
    cut: [u8; 3],
}

impl Turned {
    pub fn plain(sides: [i32; 3]) -> Self {
        Self {
            sides,
            faces: 0x3f,
            cut: [0; 3],
        }
    }
}

/// Corner and side along one axis, with the corner relative to the space. They lie before the space, touch it, are
/// inside it, span it or lie past it, in both directions.
const ALONG: [(i32, i32); 10] = [
    (-3, 2),
    (-2, 2),
    (-1, 2),
    (0, -1),
    (1, -1),
    (0, 1),
    (-2, 9),
    (4, 1),
    (5, -1),
    (6, -9),
];

/// Whether the two agree. The function is asked the first time only.
pub fn holds(meet: MeetFn) -> bool {
    static HOLDS: OnceLock<bool> = OnceLock::new();
    *HOLDS.get_or_init(|| agree(meet))
}

pub(super) fn agree(meet: MeetFn) -> bool {
    let place = [8, 18, 5];
    let one = Turned::plain(PLACE);
    ALONG.iter().all(|x| {
        ALONG.iter().all(|y| {
            ALONG.iter().all(|z| {
                let corner = [place[0] + x.0, place[1] + y.0, place[2] + z.0];
                let other = Turned::plain([x.1, y.1, z.1]);
                // SAFETY: discovery found the function through a call it matched, which passes these four arguments.
                // The function only reads them.
                let answer = unsafe { meet(&one, &place, &other, &corner) };
                (answer == OVERLAP) != is_clear(place, corner, other.sides)
            })
        })
    })
}
