//! The game's test of which parts a view's six planes let through, done for four parts at a time.
//!
//! The game tests a part's sphere first: the centre's signed distance from every plane must reach the limit stored with
//! it. Then its box: for every plane, at least one of the eight corners must lie on the inner side. Both tests are sums
//! of three products and the plane's distance, rounded after each step.
//!
//! The sphere's sums are computed here step by step as in the game, in four lanes. For the box the game tries the
//! corners until one passes; here the largest product of each axis goes into one sum. A rounded sum never falls when a
//! term grows, so this is the largest of the eight corners' sums, and it passes exactly when any of them does. That
//! argument needs finite numbers: a part or view with values that are not finite, or large enough for a product to
//! overflow, goes through the game's steps one part at a time.

use std::arch::x86_64::{
    __m128, _MM_TRANSPOSE4_PS, _mm_add_ps, _mm_and_ps, _mm_cmpge_ps, _mm_cmple_ps, _mm_loadu_ps,
    _mm_max_ps, _mm_movehl_ps, _mm_movemask_ps, _mm_mul_ps, _mm_set1_ps, _mm_setzero_ps,
    _mm_shuffle_ps,
};

use crate::game::cull::{Bounds, Planes, Sphere};

const LANES: usize = 4;
const ALL: i32 = (1 << LANES) - 1;

/// Products of two values up to this size do not overflow, nor do sums of a few such products.
const TAME: f32 = (1_u64 << 60) as f32;

/// The game's test of one part, step by step.
pub fn sees(planes: &Planes, sphere: &Sphere, bounds: &Bounds) -> bool {
    let [x, y, z, limit] = *sphere;
    let [low, high] = [0, 3].map(|at| [bounds[at], bounds[at + 1], bounds[at + 2]]);
    planes
        .iter()
        .all(|[a, b, c, d]| (y * b + x * a) + (z * c + d) >= limit)
        && planes.iter().all(|[a, b, c, d]| {
            [low[2], high[2]].iter().any(|z| {
                [low[1], high[1]].iter().any(|y| {
                    [low[0], high[0]]
                        .iter()
                        .any(|x| ((z * c + d) + y * b) + x * a >= 0.0)
                })
            })
        })
}

/// Calls `pass` with the index of each visible part, in order.
pub fn passing(planes: &Planes, spheres: &[Sphere], bounds: &[Bounds], pass: impl FnMut(u32)) {
    // SAFETY: every x86-64 processor has SSE2.
    unsafe { passing_by_four(planes, spheres, bounds, pass) }
}

#[target_feature(enable = "sse2")]
fn passing_by_four(
    planes: &Planes,
    spheres: &[Sphere],
    bounds: &[Bounds],
    mut pass: impl FnMut(u32),
) {
    let one_by_one = |from: usize, pass: &mut dyn FnMut(u32)| {
        for (at, (sphere, bounds)) in spheres.iter().zip(bounds).enumerate().skip(from) {
            if sees(planes, sphere, bounds) {
                pass(at as u32);
            }
        }
    };
    // Written so that a NaN counts as not tame.
    if !planes.iter().flatten().all(|value| value.abs() <= TAME) {
        return one_by_one(0, &mut pass);
    }
    let wide = planes.map(|plane| plane.map(|value| _mm_set1_ps(value)));
    let (sphere_fours, _) = spheres.as_chunks::<LANES>();
    let (bounds_fours, _) = bounds.as_chunks::<LANES>();
    let fours = sphere_fours.len().min(bounds_fours.len());
    for (four, (spheres, bounds)) in sphere_fours.iter().zip(bounds_fours).enumerate() {
        let near = spheres_inside(&wide, spheres);
        if near == 0 {
            continue;
        }
        let (tame, inside) = boxes_inside(&wide, bounds);
        let mut seen = near & inside & tame;
        for lane in 0..LANES {
            let bit = 1 << lane;
            if near & !tame & bit != 0 && sees(planes, &spheres[lane], &bounds[lane]) {
                seen |= bit;
            }
        }
        while seen != 0 {
            pass((four * LANES) as u32 + seen.trailing_zeros());
            seen &= seen - 1;
        }
    }
    one_by_one(fours * LANES, &mut pass);
}

// One bit for each sphere that lies inside every plane.
#[target_feature(enable = "sse2")]
fn spheres_inside(planes: &[[__m128; 4]; 6], spheres: &[Sphere; LANES]) -> i32 {
    let [mut x, mut y, mut z, mut limit] = spheres.each_ref().map(|sphere| {
        // SAFETY: the load reads the four floats of one sphere.
        unsafe { _mm_loadu_ps(sphere.as_ptr()) }
    });
    _MM_TRANSPOSE4_PS(&mut x, &mut y, &mut z, &mut limit);
    let mut inside = ALL;
    for [a, b, c, d] in planes {
        let sum = _mm_add_ps(
            _mm_add_ps(_mm_mul_ps(y, *b), _mm_mul_ps(x, *a)),
            _mm_add_ps(_mm_mul_ps(z, *c), *d),
        );
        inside &= _mm_movemask_ps(_mm_cmpge_ps(sum, limit));
        if inside == 0 {
            break;
        }
    }
    inside
}

// Two masks: the boxes whose values are all tame, and the boxes with a corner inside every plane. The second is only
// valid for boxes in the first.
#[target_feature(enable = "sse2")]
fn boxes_inside(planes: &[[__m128; 4]; 6], bounds: &[Bounds; LANES]) -> (i32, i32) {
    let [low, high] = axes(bounds);
    let limit = _mm_set1_ps(TAME * TAME);
    let mut tame = ALL;
    for value in low.iter().chain(&high) {
        // Squaring drops the sign, and a NaN compares false.
        tame &= _mm_movemask_ps(_mm_cmple_ps(_mm_mul_ps(*value, *value), limit));
    }
    let mut inside = _mm_cmpge_ps(limit, limit);
    for [a, b, c, d] in planes {
        let far = |axis: usize, by: __m128| {
            _mm_max_ps(_mm_mul_ps(low[axis], by), _mm_mul_ps(high[axis], by))
        };
        let sum = _mm_add_ps(
            _mm_add_ps(_mm_add_ps(far(2, *c), *d), far(1, *b)),
            far(0, *a),
        );
        inside = _mm_and_ps(inside, _mm_cmpge_ps(sum, _mm_setzero_ps()));
    }
    (tame, _mm_movemask_ps(inside))
}

// The x, y and z of four boxes' low corners, then of their high corners.
#[target_feature(enable = "sse2")]
fn axes(bounds: &[Bounds; LANES]) -> [[__m128; 3]; 2] {
    let [first, last] = [0, 2].map(|at| {
        bounds.each_ref().map(|bounds| {
            // SAFETY: the load reads four of the box's six floats, the first four or the last four.
            unsafe { _mm_loadu_ps(bounds[at..at + LANES].as_ptr()) }
        })
    });
    // `first` holds low x, low y, low z, high x of each box; `last` holds low z, high x, high y, high z.
    let [mut low_x, mut low_y, mut low_z, mut high_x] = first;
    _MM_TRANSPOSE4_PS(&mut low_x, &mut low_y, &mut low_z, &mut high_x);
    // Only the upper halves are needed: high y and high z.
    let ab = _mm_movehl_ps(last[1], last[0]);
    let cd = _mm_movehl_ps(last[3], last[2]);
    let high_y = _mm_shuffle_ps::<0b10_00_10_00>(ab, cd);
    let high_z = _mm_shuffle_ps::<0b11_01_11_01>(ab, cd);
    [[low_x, low_y, low_z], [high_x, high_y, high_z]]
}
