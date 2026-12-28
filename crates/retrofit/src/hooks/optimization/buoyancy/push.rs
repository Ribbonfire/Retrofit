//! The water's push on one part, bit for bit as the game computes it in its functions 0x6bad50, 0x24f560, 0x24e8e0 and
//! 0x909030 (1.1.0.917) and in the arithmetic between their calls. Every product and sum keeps the game's order,
//! because another order rounds differently.

use std::arch::x86_64::{
    __m128, _mm_add_ps, _mm_cmpeq_ps, _mm_cmplt_ps, _mm_cmpunord_ps, _mm_loadu_ps, _mm_movemask_ps,
    _mm_mul_ps, _mm_set_ps, _mm_set1_ps, _mm_shuffle_ps, _mm_storeu_ps, _mm_sub_ps, _mm_xor_ps,
};

use crate::game::bullet::shape::Matrix;
use crate::game::buoyancy::Rotation;

#[cfg(test)]
mod tests;

type Vector = [f32; 3];

/// The side of a block, in metres.
const BLOCK: f32 = 0.25;
/// A push or speed whose square is below this counts as zero. It is `f32::EPSILON` squared.
const NOTHING: f32 = f32::from_bits(0x2880_0000);
/// The push of a cubic metre of water on a part of density 1.
const LIFT: f32 = 25.0;
const DRAG: f32 = 0.15;
/// Drag along the water's surface, as a share of the vertical drag.
const SIDEWAYS: f32 = 0.1;

/// What the push on a part depends on besides its place and motion.
#[derive(Clone, Copy, Default)]
pub struct Stuff {
    pub friction: f32,
    pub density: f32,
    /// In blocks.
    pub size: Vector,
    /// From the part's corner to its centre.
    pub centre: Vector,
}

/// Where the body is and how it moves.
#[derive(Clone, Copy)]
pub struct Motion {
    pub transform: Matrix,
    pub origin: Vector,
    pub velocity: Vector,
    pub spin: Vector,
}

/// The push on one part, and the vector from the body's origin to where it acts.
#[derive(Clone, Copy)]
pub struct Push {
    pub force: Vector,
    pub arm: Vector,
    /// Average depth of the part's four lowest corners.
    pub depth: f32,
}

/// A part's transform within its body, from its position and then its z and x axes, in blocks.
pub fn place(place: &[i32; 9], centre: &Vector) -> Matrix {
    let [p0, p1, p2, z0, z1, z2, x0, x1, x2] = place.map(|n| n as f32);
    let x = [x0, x1, x2];
    let y = [z1 * x2 - z2 * x1, z2 * x0 - z0 * x2, z0 * x1 - z1 * x0];
    let z = [z0, z1, z2];
    let mut made = [[0.0; 4]; 4];
    for row in 0..3 {
        // The game multiplies by the identity here as well, which decides the signs of the zeros.
        let (a, b, c) = (x[row], y[row], z[row]);
        made[row] = [
            (a + 0.0 * b) + 0.0 * c,
            (0.0 * a + b) + 0.0 * c,
            (0.0 * a + 0.0 * b) + c,
            0.0,
        ];
        let position = [p0, p1, p2][row];
        made[3][row] = ((centre[0] * a + centre[1] * b) + centre[2] * c) + position * BLOCK;
    }
    made
}

/// The push on a part at `place` in the moving body, from water that reaches up to the height `surface`.
pub fn push(motion: &Motion, place: &Matrix, stuff: &Stuff, surface: f32, fixed: bool) -> Push {
    let (turned, at) = in_world(&motion.transform, place);
    let arm = [
        at[0] - motion.origin[0],
        at[1] - motion.origin[1],
        at[2] - motion.origin[2],
    ];
    let (spin, velocity) = (&motion.spin, &motion.velocity);
    let speed = [
        (arm[2] * spin[1] - arm[1] * spin[2]) + velocity[0],
        (arm[0] * spin[2] - arm[2] * spin[0]) + velocity[1],
        (arm[1] * spin[0] - arm[0] * spin[1]) + velocity[2],
    ];
    let (force, depth) = force(&at, &rotation(&turned), &speed, stuff, surface, fixed);
    Push { force, arm, depth }
}

/// Whether the game queues this push.
pub fn counts(force: &Vector) -> bool {
    square(force) >= NOTHING
}

fn square(of: &Vector) -> f32 {
    (of[0] * of[0] + of[1] * of[1]) + of[2] * of[2]
}

fn in_world(body: &Matrix, place: &Matrix) -> (Matrix, Vector) {
    let mut turned = [[0.0; 4]; 4];
    // SAFETY: the rows are four floats each.
    unsafe {
        let [p0, p1, p2] = [0, 1, 2].map(|row: usize| _mm_loadu_ps(place[row].as_ptr()));
        for row in 0..3 {
            let [m0, m1, m2] = [0, 1, 2].map(|column: usize| _mm_set1_ps(body[row][column]));
            let sum = _mm_add_ps(
                _mm_add_ps(_mm_mul_ps(p0, m0), _mm_mul_ps(p1, m1)),
                _mm_mul_ps(p2, m2),
            );
            _mm_storeu_ps(turned[row].as_mut_ptr(), sum);
        }
    }
    let p = &place[3];
    let m = body;
    let at = [
        (m[0][0] * p[0] + m[0][1] * p[1]) + (m[0][2] * p[2] + m[3][0]),
        (m[1][2] * p[2] + m[1][0] * p[0]) + (m[1][1] * p[1] + m[3][1]),
        (m[2][2] * p[2] + m[2][0] * p[0]) + (m[2][1] * p[1] + m[3][2]),
    ];
    (turned, at)
}

/// The rotation in a matrix, as a quaternion.
pub fn rotation(m: &Matrix) -> Rotation {
    let sum = (m[0][0] + m[1][1]) + m[2][2];
    if sum > 0.0 {
        let root = (sum + 1.0).sqrt();
        let half = 0.5 / root;
        return [
            (m[2][1] - m[1][2]) * half,
            (m[0][2] - m[2][0]) * half,
            (m[1][0] - m[0][1]) * half,
            root * 0.5,
        ];
    }
    let i = if m[0][0] >= m[1][1] {
        if m[2][2] > m[0][0] { 2 } else { 0 }
    } else if m[2][2] > m[1][1] {
        2
    } else {
        1
    };
    let (j, k) = ((i + 1) % 3, (i + 2) % 3);
    let root = (((m[i][i] - m[j][j]) - m[k][k]) + 1.0).sqrt();
    let half = 0.5 / root;
    let mut made = [0.0; 4];
    made[i] = root * 0.5;
    made[3] = (m[k][j] - m[j][k]) * half;
    made[j] = (m[i][j] + m[j][i]) * half;
    made[k] = (m[k][i] + m[i][k]) * half;
    made
}

/// The force on a box, and its depth.
pub fn force(
    at: &Vector,
    rotation: &Rotation,
    speed: &Vector,
    stuff: &Stuff,
    surface: f32,
    fixed: bool,
) -> (Vector, f32) {
    let size = &stuff.size;
    let [low0, low1, low2, low3] = lowest(&corners(at, rotation, size));
    // Written so that a NaN takes the game's branch.
    let below = |z: f32| {
        if z >= surface {
            None
        } else {
            Some(surface - z)
        }
    };
    let mut deep = below(low0[2]).unwrap_or(0.0);
    for corner in [low1, low2, low3] {
        if let Some(by) = below(corner[2]) {
            deep += by;
        }
    }
    let depth = deep * 0.25;
    if fixed {
        return ([0.0; 3], depth);
    }
    let (u, v) = (minus(&low3, &low1), minus(&low3, &low2));
    let (m, n) = (minus(&low0, &low1), minus(&low0, &low2));
    let area = (twice(&n, &m) + twice(&v, &u)) * 0.5;
    let whole = (size[1] * size[0]) * (size[2] * 0.015_625);
    let volume = area * depth;
    let volume = if volume < whole { volume } else { whole };
    let lift = (volume * stuff.density) * LIFT;
    let square = square(speed);
    if square >= NOTHING {
        let length = square.sqrt();
        let one = 1.0 / length;
        let drag = length * DRAG;
        let sideways = stuff.friction * SIDEWAYS;
        let against = |speed: f32| -(speed * one) * drag;
        return (
            [
                against(speed[0]) * sideways,
                against(speed[1]) * sideways,
                against(speed[2]) * stuff.friction + lift,
            ],
            depth,
        );
    }
    ([0.0, 0.0, lift], depth)
}

fn minus(a: &Vector, b: &Vector) -> Vector {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

// Twice the area of the triangle with the sides `a` and `b`.
fn twice(a: &Vector, b: &Vector) -> f32 {
    let x = a[2] * b[1] - a[1] * b[2];
    let y = a[0] * b[2] - a[2] * b[0];
    let z = a[1] * b[0] - a[0] * b[1];
    ((y * y + x * x) + z * z).sqrt()
}

/// The corners of a box: x, y and z of the first four, then of the last four.
struct Corners([[__m128; 3]; 2]);

fn corners(at: &Vector, rotation: &Rotation, size: &Vector) -> Corners {
    // SAFETY: SSE2 is in every x86-64 processor.
    unsafe {
        let [x, y, z, w] = rotation.map(|n| _mm_set1_ps(n));
        let [h0, h1, h2] = size.map(|n| n * 0.125);
        let v0 = _mm_set1_ps(h0);
        let v1 = _mm_set_ps(-h1, -h1, h1, h1);
        let v2 = _mm_set_ps(-h2, h2, -h2, h2);
        let minus = _mm_set1_ps(-0.0);
        let (mul, add, sub) = (
            |a, b| _mm_mul_ps(a, b),
            |a, b| _mm_add_ps(a, b),
            |a, b| _mm_sub_ps(a, b),
        );
        let a = sub(add(mul(v0, w), mul(y, v2)), mul(z, v1));
        let b = sub(add(mul(z, v0), mul(v1, w)), mul(x, v2));
        let c = sub(add(mul(x, v1), mul(w, v2)), mul(v0, y));
        let d = sub(sub(_mm_xor_ps(mul(x, v0), minus), mul(v1, y)), mul(z, v2));
        let turned = [
            add(sub(sub(mul(a, w), mul(d, x)), mul(b, z)), mul(c, y)),
            add(sub(sub(mul(b, w), mul(d, y)), mul(c, x)), mul(a, z)),
            add(sub(sub(mul(c, w), mul(d, z)), mul(a, y)), mul(b, x)),
        ];
        let at = at.map(|n| _mm_set1_ps(n));
        // Corner 7 - n lies opposite corner n. Rounding is symmetric about zero, so the negated offset gives the same
        // sum.
        let first = [0, 1, 2].map(|axis: usize| add(at[axis], turned[axis]));
        let last = [0, 1, 2].map(|axis: usize| {
            let opposite = _mm_xor_ps(turned[axis], minus);
            add(at[axis], reversed(opposite))
        });
        Corners([first, last])
    }
}

fn reversed(four: __m128) -> __m128 {
    // SAFETY: SSE2 is in every x86-64 processor.
    unsafe { _mm_shuffle_ps::<0b00_01_10_11>(four, four) }
}

/// The four lowest corners, lowest first. Corners of equal height keep their order, as in the game's sort.
fn lowest(corners: &Corners) -> [Vector; 4] {
    let mut flat = [[0.0f32; 8]; 3];
    let [first, last] = &corners.0;
    // SAFETY: each half has four floats. SSE2 is in every x86-64 processor.
    let ranks = unsafe {
        for (axis, to) in flat.iter_mut().enumerate() {
            _mm_storeu_ps(to.as_mut_ptr(), first[axis]);
            _mm_storeu_ps(to.as_mut_ptr().add(4), last[axis]);
        }
        let halves = [first[2], last[2]];
        if _mm_movemask_ps(_mm_cmpunord_ps(halves[0], halves[1])) != 0 {
            sorted(&flat[2])
        } else {
            ranked(&flat[2], halves)
        }
    };
    [0, 1, 2, 3].map(|rank: usize| {
        let corner = ranks[rank] as usize;
        [flat[0][corner], flat[1][corner], flat[2][corner]]
    })
}

// Sorts the corners by height, counting for each the corners that go before it.
//
// # Safety
// SSE2, which every x86-64 processor has.
unsafe fn ranked(heights: &[f32; 8], halves: [__m128; 2]) -> [u8; 8] {
    let mut order = [0; 8];
    for (corner, &height) in heights.iter().enumerate() {
        // SAFETY: the caller's contract.
        let before = unsafe {
            let own = _mm_set1_ps(height);
            let lower = |half| _mm_movemask_ps(_mm_cmplt_ps(half, own)) as u32;
            let level = |half| _mm_movemask_ps(_mm_cmpeq_ps(half, own)) as u32;
            let level = level(halves[0]) | level(halves[1]) << 4;
            lower(halves[0]) | lower(halves[1]) << 4 | level & ((1 << corner) - 1)
        };
        order[before.count_ones() as usize & 7] = corner as u8;
    }
    order
}

// The game's insertion sort. It decides where a NaN height goes: any `no_lower` comparison with one is false.
fn sorted(heights: &[f32; 8]) -> [u8; 8] {
    let mut order = [0u8, 1, 2, 3, 4, 5, 6, 7];
    let no_lower = |corner: u8, than: u8| heights[corner as usize] >= heights[than as usize];
    for next in 1..8 {
        let own = order[next];
        let mut to = next;
        if no_lower(own, order[0]) {
            while !no_lower(own, order[to - 1]) {
                order[to] = order[to - 1];
                to -= 1;
            }
        } else {
            order.copy_within(0..next, 1);
            to = 0;
        }
        order[to] = own;
    }
    order
}
