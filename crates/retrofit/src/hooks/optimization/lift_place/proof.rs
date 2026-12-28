//! Compares the lever's box rotation and overlap test with the game's functions.

use std::ffi::c_int;
use std::sync::OnceLock;

use super::{Game, PLACE, TurnFn, is_clear, second, turned};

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

/// Whether the game's functions and the lever's agree. Only the first call runs the comparison.
pub(super) fn holds(game: &Game) -> bool {
    static HOLDS: OnceLock<bool> = OnceLock::new();
    *HOLDS.get_or_init(|| turn_alike(game.turn) && agree(game.meet))
}

/// Rotates one box into every orientation a shape can have in a body.
pub(super) fn turn_alike(turn: TurnFn) -> bool {
    const SIDES: [i32; 3] = [3, 5, 7];
    let along = |axis: usize, step| std::array::from_fn(|at| if at == axis { step } else { 0 });
    let mut ways = (0..3).flat_map(|axis| [along(axis, 1), along(axis, -1)]);
    let ways: [[i32; 3]; 6] = std::array::from_fn(|_| ways.next().unwrap_or_default());
    ways.iter().all(|third| {
        ways.iter().all(|first| {
            let second = second(third, first);
            if second == [0; 3] {
                // Both sides on one axis, which no shape has.
                return true;
            }
            let mut room = Turned::plain([0; 3]);
            // SAFETY: discovery matched the function's whole body. It reads the four arrays and writes the result to
            // `room`.
            unsafe { turn(&SIDES, &mut room, third, &second, first) };
            room.sides == turned(&SIDES, third, &second, first)
        })
    })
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
