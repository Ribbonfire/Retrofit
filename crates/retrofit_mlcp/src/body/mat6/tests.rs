use super::*;
use crate::test_support::Lcg;

/// B B^T + `shift` I for a random B: symmetric, positive definite for `shift` > 0.
fn spd(rng: &mut Lcg, shift: f64) -> Mat6 {
    let b: Mat6 = std::array::from_fn(|_| std::array::from_fn(|_| f64::from(rng.value())));
    std::array::from_fn(|i| {
        std::array::from_fn(|j| dot(&b[i], &b[j]) + if i == j { shift } else { 0.0 })
    })
}

fn multiply(a: &Mat6, b: &Mat6) -> Mat6 {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..6).map(|k| a[i][k] * b[k][j]).sum()))
}

fn largest_difference(a: &Mat6, b: &Mat6) -> f64 {
    a.iter()
        .flatten()
        .zip(b.iter().flatten())
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f64::max)
}

#[test]
fn the_factor_solves_with_the_leading_block() {
    let mut rng = Lcg(11);
    for d in 1..=6 {
        let a = spd(&mut rng, 0.5);
        let mut l = a;
        let mut inv = [0.0; 6];
        cholesky(&mut l, d, &mut inv, 0.0).unwrap();
        let x_true: Vec6 =
            std::array::from_fn(|k| if k < d { f64::from(rng.value()) } else { 0.0 });
        let mut b: Vec6 = std::array::from_fn(|i| {
            if i < d {
                dot(&a[i][..d], &x_true[..d])
            } else {
                0.0
            }
        });
        forward(&l, &inv, d, &mut b);
        backward(&l, &inv, d, &mut b);
        for k in 0..d {
            assert!((b[k] - x_true[k]).abs() < 1e-12, "d {d}: x[{k}]");
        }
        assert!(b[d..].iter().all(|&v| v == 0.0), "d {d}: past the block");
    }
}

#[test]
fn the_inverse_times_the_matrix_is_the_identity_on_the_leading_block() {
    let mut rng = Lcg(14);
    for d in 1..=6 {
        let a = spd(&mut rng, 0.5);
        let mut l = a;
        let mut inv = [0.0; 6];
        cholesky(&mut l, d, &mut inv, 0.0).unwrap();
        let m = inverse(&l, &inv, d);
        for (i, row) in m.iter().enumerate() {
            for (j, &value) in row.iter().enumerate() {
                if i < d && j < d {
                    let product: f64 = (0..d).map(|k| a[i][k] * m[k][j]).sum();
                    let expected = if i == j { 1.0 } else { 0.0 };
                    assert!((product - expected).abs() < 1e-12, "d {d}: [{i}][{j}]");
                } else {
                    assert_eq!(value, 0.0, "d {d}: [{i}][{j}] past the block");
                }
            }
        }
    }
}

#[test]
fn a_pivot_at_or_under_the_floor_is_refused() {
    // Rank 1: the second pivot is zero in exact arithmetic.
    let mut a = ZERO;
    a[0][..2].fill(1.0);
    a[1][..2].fill(1.0);
    let mut inv = [0.0; 6];
    assert!(cholesky(&mut a, 2, &mut inv, 0.0).is_err());
    let mut b = IDENTITY;
    b[1][1] = 1e-12;
    let mut factor = b;
    assert!(cholesky(&mut factor, 2, &mut inv, 0.0).is_ok());
    let mut factor = b;
    assert!(cholesky(&mut factor, 2, &mut inv, 1e-10).is_err());
    let mut nan = IDENTITY;
    nan[0][0] = f64::NAN;
    assert!(cholesky(&mut nan, 6, &mut inv, 0.0).is_err());
}

#[test]
fn jacobi_gives_orthonormal_eigenvectors_that_rebuild_the_matrix() {
    let mut rng = Lcg(12);
    for shift in [0.5, 0.0, -0.3] {
        let a = spd(&mut rng, shift);
        let (values, v) = jacobi(a);
        let vt: Mat6 = std::array::from_fn(|i| std::array::from_fn(|j| v[j][i]));
        assert!(largest_difference(&multiply(&vt, &v), &IDENTITY) < 1e-12);
        let lambda: Mat6 =
            std::array::from_fn(|i| std::array::from_fn(|j| if i == j { values[i] } else { 0.0 }));
        let rebuilt = multiply(&multiply(&v, &lambda), &vt);
        assert!(largest_difference(&rebuilt, &a) < 1e-12, "shift {shift}");
    }
}

#[test]
fn jacobi_keeps_zero_rows_and_columns_out() {
    let mut rng = Lcg(13);
    let full = spd(&mut rng, 0.5);
    let mut a = ZERO;
    for i in 0..3 {
        a[i][..3].copy_from_slice(&full[i][..3]);
    }
    let (values, v) = jacobi(a);
    for e in 0..6 {
        if values[e] != 0.0 {
            assert!(
                v[3..].iter().all(|row| row[e] == 0.0),
                "eigenvector {e} leaks past the block"
            );
        }
    }
    assert_eq!(values.iter().filter(|&&value| value == 0.0).count(), 3);
}
