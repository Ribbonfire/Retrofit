use super::*;
use crate::hooks::optimization::test_choices::Choices;

fn stuff(size: Vector, friction: f32, density: f32) -> Stuff {
    Stuff {
        friction,
        density,
        size,
        centre: size.map(|blocks| blocks * 0.125),
    }
}

/// The expected values come from the game's own function, for a box deep in the water, one at the surface and one above
/// it.
#[test]
fn the_force_is_the_game_s_to_the_last_bit() {
    let cases = [
        (
            [-88.478134, 239.77026, -4.0431376],
            [0, 0x3f06_234f, 0x3f24_6b75, 0x3f0f_35d2],
            [2.6228666, 0.4367776, -2.9486752],
            stuff([7.0, 6.0, 7.0], 0.7266888, 17.0),
            -0.76029146,
            ([0xbcea_35d5, 0xbb9c_0258, 0x44f4_1549], 0x407f_4ba6),
        ),
        (
            [-195.6965, -133.31677, -0.9057522],
            [0x3f54_000f, 0, 0xbea9_b9be, 0xbee7_6ea0],
            [-2.9947624, 1.7788363, 2.16777],
            stuff([8.0, 1.0, 15.0], 0.83006716, 6.0),
            -0.62546015,
            ([0x3d18_bb1a, 0xbcb5_705c, 0x4292_0378], 0x3f7a_1d98),
        ),
        (
            [18.0, -113.0, 2.875],
            [0x3f3a_c6fb, 0, 0xbf19_2e56, 0x3ea9_89df],
            [-2.3900485, 2.4641352, 0.14583969],
            stuff([11.0, 3.0, 12.0], 0.86102045, 5.0),
            0.5334854,
            ([0x3cfc_df54, 0xbd02_5aff, 0xbc9a_4d35], 0),
        ),
    ];
    for (at, rotation, speed, stuff, surface, wanted) in cases {
        let (got, depth) = force(
            &at,
            &rotation.map(f32::from_bits),
            &speed,
            &stuff,
            surface,
            false,
        );
        assert_eq!((got.map(f32::to_bits), depth.to_bits()), wanted);
    }
}

#[test]
fn a_box_at_rest_deep_in_the_water_is_pushed_up_by_its_volume() {
    let still = [0.0, 0.0, 0.0, 1.0];
    let boxed = stuff([4.0, 4.0, 4.0], 0.5, 3.0);
    let (up, depth) = force(&[0.0, 0.0, -9.5], &still, &[0.0; 3], &boxed, 0.0, false);
    // One cubic metre, with its lowest corners 10 metres down.
    assert_eq!((up, depth), ([0.0, 0.0, 75.0], 10.0));
    let (none, depth) = force(&[0.0, 0.0, -9.5], &still, &[0.0; 3], &boxed, 0.0, true);
    assert_eq!((none, depth), ([0.0; 3], 10.0));
    assert!(counts(&up) && !counts(&none));
}

#[test]
fn a_part_s_place_is_its_corner_and_its_turned_centre() {
    // The z axis points along y and the x axis along -x, which puts the y axis along z.
    let made = place(&[4, 8, -12, 0, 1, 0, -1, 0, 0], &[0.5, 0.25, 0.125]);
    assert_eq!(made[3], [1.0 - 0.5, 2.0 + 0.125, -3.0 + 0.25, 0.0]);
    assert_eq!(made[0], [-1.0, 0.0, 0.0, 0.0]);
    assert_eq!(made[1], [0.0, 0.0, 1.0, 0.0]);
    assert_eq!(made[2], [0.0, 1.0, 0.0, 0.0]);
}

#[test]
fn a_point_of_a_turning_body_moves_with_it() {
    let mut transform = [[0.0; 4]; 4];
    for (axis, row) in transform.iter_mut().take(3).enumerate() {
        row[axis] = 1.0;
    }
    let motion = Motion {
        transform,
        origin: [1.0, 0.0, 0.0],
        velocity: [0.0, 0.0, 0.0],
        spin: [0.0, 0.0, 2.0],
    };
    let boxed = stuff([1.0; 3], 1.0, 0.0);
    let there = place(&[12, 0, 0, 0, 0, 1, 1, 0, 0], &[0.0; 3]);
    let push = push(&motion, &there, &boxed, -5.0, false);
    // Two metres from the axis the point moves along y at 4 m/s, and the drag opposes that.
    assert_eq!(push.arm, [2.0, 0.0, 0.0]);
    assert!(push.force[1] < 0.0, "{:?}", push.force);
    assert_eq!((push.force[0], push.depth), (-0.0, 0.0));
}

/// Rotations of a body: each row gives a world axis in the body's axes.
const AROUND: [[f32; 4]; 3] = [
    [0.0, 0.0, 1.0, 0.0],
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
];
const ABOUT_X: [[f32; 4]; 3] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 0.0, -1.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
];

fn moving([x, y, z]: [[f32; 4]; 3], velocity: Vector, spin: Vector) -> Motion {
    Motion {
        transform: [x, y, z, [10.0, 20.0, 30.0, 1.0]],
        origin: [7.0, 18.0, 29.0],
        velocity,
        spin,
    }
}

#[test]
fn a_part_of_a_turned_body_is_where_and_how_the_body_has_it() {
    // Two metres long, a quarter wide and high, and centred on its corner.
    let mut beam = stuff([8.0, 1.0, 1.0], 1.0, 0.0);
    beam.centre = [0.0; 3];
    let depth = |body, part: [i32; 9]| {
        let push = push(
            &moving(body, [0.0; 3], [0.0; 3]),
            &place(&part, &beam.centre),
            &beam,
            40.0,
            false,
        );
        (push.arm, push.depth)
    };
    // The body's x points along the world's y, its y along z and its z along x. The part is at 1, 2, 3 metres and lies
    // along the body's x.
    let part = [4, 8, 12, 0, 0, 1, 1, 0, 0];
    let lying = 40.0 - (32.0 - 0.125);
    assert_eq!(depth(AROUND, part), ([6.0, 3.0, 3.0], lying));
    // The body's y points along z and its z along -y. The part lies along the body's y, so it stands upright.
    let part = [4, 8, 12, 0, 0, 1, 0, 1, 0];
    let standing = 40.0 - (32.0 - 1.0);
    assert_eq!(depth(ABOUT_X, part), ([4.0, -1.0, 3.0], standing));
}

#[test]
fn a_part_is_held_back_by_how_fast_the_water_meets_it() {
    let mut choices = Choices::new(5);
    let boxed = stuff([1.0; 3], 1.0, 0.0);
    for _ in 0..200 {
        let mut three = |reach: f32| [(); 3].map(|()| choices.float(-reach, reach));
        let (velocity, spin) = (three(5.0), three(3.0));
        let motion = moving(AROUND, velocity, spin);
        let there = place(&[4, 8, 12, 0, 0, 1, 1, 0, 0], &[0.0; 3]);
        let push = push(&motion, &there, &boxed, -5.0, false);
        // The cross product of the spin and the arm, by components.
        let (s, a) = (spin.map(f64::from), push.arm.map(f64::from));
        for (axis, own) in velocity.into_iter().enumerate() {
            let (next, last) = ((axis + 1) % 3, (axis + 2) % 3);
            let speed = s[next] * a[last] - s[last] * a[next] + f64::from(own);
            let share = if axis == 2 { 0.15 } else { 0.015 };
            let wanted = -speed * share;
            let off = (f64::from(push.force[axis]) - wanted).abs();
            assert!(off < 1e-5, "{axis}: {:?} for {wanted}", push.force);
        }
    }
}

#[test]
fn a_push_counts_from_the_smallest_the_game_queues() {
    let least = f32::EPSILON;
    assert!(counts(&[0.0, least, 0.0]));
    assert!(!counts(&[0.0, least * 0.999, 0.0]));
    assert!(!counts(&[f32::NAN; 3]));
}

#[test]
fn a_rotation_is_the_one_its_matrix_was_made_from() {
    let mut choices = Choices::new(11);
    // How many cases took each of the function's four branches.
    let mut ways = [0; 4];
    for _ in 0..4000 {
        let some = [(); 4].map(|()| f64::from(choices.float(-1.0, 1.0)));
        let length = some.iter().map(|n| n * n).sum::<f64>().sqrt();
        if length < 0.1 {
            continue;
        }
        let [x, y, z, w] = some.map(|n| n / length);
        let matrix = [
            [
                w * w + x * x - y * y - z * z,
                2.0 * (x * y - z * w),
                2.0 * (x * z + y * w),
            ],
            [
                2.0 * (x * y + z * w),
                w * w - x * x + y * y - z * z,
                2.0 * (y * z - x * w),
            ],
            [
                2.0 * (x * z - y * w),
                2.0 * (y * z + x * w),
                w * w - x * x - y * y + z * z,
            ],
        ];
        let mut rows = [[0.0; 4]; 4];
        for (row, from) in rows.iter_mut().zip(matrix) {
            row[..3].copy_from_slice(&from.map(|n| n as f32));
        }
        let trace = matrix[0][0] + matrix[1][1] + matrix[2][2];
        let longest = [x, y, z].map(f64::abs);
        let way = (0..3).max_by(|&a, &b| longest[a].total_cmp(&longest[b]));
        ways[if trace > 0.0 { 3 } else { way.unwrap_or(0) }] += 1;
        let made = rotation(&rows).map(f64::from);
        // A quaternion and its negative are the same rotation.
        let along: f64 = made.iter().zip([x, y, z, w]).map(|(a, b)| a * b).sum();
        assert!((along.abs() - 1.0).abs() < 1e-5, "{made:?}");
        let size: f64 = made.iter().map(|n| n * n).sum();
        assert!((size - 1.0).abs() < 1e-5, "{made:?}");
    }
    assert!(ways.iter().all(|&count| count > 200), "{ways:?}");
}

#[test]
fn heights_are_ordered_as_the_game_s_sort_leaves_them() {
    let ranks = |heights: [f32; 8]| {
        // SAFETY: SSE2 is in every x86-64 processor.
        unsafe {
            let half = |at: usize| _mm_loadu_ps(heights.as_ptr().add(at));
            ranked(&heights, [half(0), half(4)])
        }
    };
    let level = [3.0, 1.0, 1.0, 2.0, -0.0, 0.0, 9.0, 1.0];
    assert_eq!(ranks(level), [4, 5, 1, 2, 7, 3, 0, 6]);
    assert_eq!(sorted(&level), ranks(level));
    // A NaN goes to the front when its turn comes.
    let none = [3.0, 1.0, f32::NAN, 2.0, 5.0, 6.0, 7.0, 8.0];
    assert_eq!(sorted(&none)[7], 7);
}
