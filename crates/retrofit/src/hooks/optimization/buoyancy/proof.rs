//! Compares our place, rotation and force functions with the game's own, once, before the first use.
//!
//! Discovery's digests leave out the addresses the game's code reads its constants from, so a match does not show that
//! the constants still have the same values. For these three functions the comparison does. The arithmetic between them
//! (`push::push`) has no function in the game to compare with.

use std::mem;
use std::sync::OnceLock;

use super::push::{self, Stuff};
use super::{Game, Part, Shape};
use crate::game::bullet::shape::Matrix;

const CASES: u32 = 256;
/// The directions a part's axis can point in.
const WAYS: [[i32; 3]; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];

static HOLDS: OnceLock<bool> = OnceLock::new();

/// Whether our three functions give the game's results to the last bit.
///
/// # Safety
/// `game` holds the game's functions, and this thread runs its code.
pub unsafe fn holds(game: &Game) -> bool {
    // SAFETY: the caller's contract.
    *HOLDS.get_or_init(|| unsafe { compared(game) })
}

/// A pseudo-random sequence, the same in every run.
struct Numbers(u32);

impl Numbers {
    fn below(&mut self, end: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) % end
    }

    /// Between -`reach` and `reach`.
    fn within(&mut self, reach: f32) -> f32 {
        (self.below(1 << 16) as f32 / 32_768.0 - 1.0) * reach
    }
}

/// # Safety
/// As for `holds`.
pub(super) unsafe fn compared(game: &Game) -> bool {
    let mut numbers = Numbers(1);
    // SAFETY: the caller's contract.
    (0..CASES).all(|case| unsafe { same(game, case, &mut numbers) })
}

// # Safety
// As for `holds`.
unsafe fn same(game: &Game, case: u32, numbers: &mut Numbers) -> bool {
    // SAFETY: structs of numbers and raw pointers, which may be all zero bytes.
    let (mut part, mut shape): (Part, Shape) =
        unsafe { (mem::zeroed(), mem::MaybeUninit::zeroed().assume_init()) };
    shape.size = [12, 5, 12].map(|most| 1 + numbers.below(most) as i32);
    shape.centre = shape.size.map(|blocks| blocks as f32 * 0.125);
    let way = numbers.below(6) as usize;
    let other = (way / 2 * 2 + 2 + numbers.below(4) as usize) % 6;
    let at = [0; 3].map(|_: i32| numbers.below(400) as i32 - 200);
    for (to, values) in part.place.chunks_mut(3).zip([at, WAYS[way], WAYS[other]]) {
        to.copy_from_slice(&values);
    }
    part.shape = &raw const shape;
    let mut place = [[0.0; 4]; 4];
    // SAFETY: the function reads only the part's place and its shape's centre.
    unsafe { (game.place)(&raw const part, &mut place) };
    if bits(&place) != bits(&push::place(&part.place, &shape.centre)) {
        return false;
    }

    let turned = turned([0; 4].map(|_: i32| numbers.within(1.0)), &place);
    let mut rotation = [0.0; 4];
    // SAFETY: a matrix and room for a rotation.
    unsafe { (game.rotation)(&raw const turned, &mut rotation) };
    if rotation.map(f32::to_bits) != push::rotation(&turned).map(f32::to_bits) {
        return false;
    }

    let stuff = Stuff {
        friction: numbers.within(1.0),
        density: numbers.below(20) as f32,
        size: shape.size.map(|blocks| blocks as f32),
        centre: shape.centre,
    };
    let at = [300.0, 300.0, 3.0].map(|reach| numbers.within(reach));
    // Every eighth box is at rest: the game computes no drag then.
    let reach = if case.is_multiple_of(8) { 0.0 } else { 3.0 };
    let speed = [0; 3].map(|_: i32| numbers.within(reach));
    let (surface, fixed) = (numbers.within(1.0), case % 16 == 1);
    let (mut force, mut depth) = ([0.0; 3], 0.0);
    // SAFETY: the function reads the four vectors and writes the force and the depth.
    unsafe {
        (game.force)(
            &mut force,
            &raw const at,
            &raw const rotation,
            &raw const speed,
            &raw const stuff.size,
            stuff.friction,
            stuff.density as i32,
            &mut depth,
            surface,
            fixed,
        );
    }
    let (ours, deep) = push::force(&at, &rotation, &speed, &stuff, surface, fixed);
    force.map(f32::to_bits) == ours.map(f32::to_bits) && depth.to_bits() == deep.to_bits()
}

/// `of` turned by the quaternion `by`, which need not be normalized.
fn turned(by: [f32; 4], of: &Matrix) -> Matrix {
    let length = by.iter().map(|n| n * n).sum::<f32>().sqrt().max(0.1);
    let [x, y, z, w] = by.map(|n| n / length);
    let turn = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    let mut made = [[0.0; 4]; 4];
    for (row, by) in made.iter_mut().zip(turn) {
        for (column, to) in row.iter_mut().take(3).enumerate() {
            *to = by[0] * of[0][column] + by[1] * of[1][column] + by[2] * of[2][column];
        }
    }
    made
}

fn bits(matrix: &Matrix) -> [[u32; 4]; 4] {
    matrix.map(|row| row.map(f32::to_bits))
}
