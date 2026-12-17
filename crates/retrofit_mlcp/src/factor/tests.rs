use super::*;
use crate::dense::Dense;
use crate::test_support::{Lcg, cpu, sparse_spd};

const N: usize = 90;

// The factor's methods are AVX2 functions, callable from a test only through these. Each factor here is made
// with `cpu()`'s `Avx2Fma` proof, so the CPU has AVX2 and FMA.

fn factor_rows(factor: &mut Factor, a: &impl Elements, rows: &[usize]) -> Result<(), NotPositive> {
    // SAFETY: AVX2 and FMA, proven by the factor's `Avx2Fma` (see above).
    unsafe { factor.factor(a, rows) }
}

fn extend_rows(factor: &mut Factor, a: &impl Elements, rows: &[usize]) -> Result<(), NotPositive> {
    // SAFETY: as for `factor_rows`.
    unsafe { factor.extend(a, rows) }
}

fn remove_at(factor: &mut Factor, position: usize) {
    // SAFETY: as for `factor_rows`.
    unsafe { factor.remove(position) }
}

fn substitute(factor: &Factor, rhs: &mut [f64]) {
    // SAFETY: as for `factor_rows`.
    unsafe { factor.substitute(rhs) }
}

/// `L L^T` over the factor's set against `A[S][S]`, and `inv` against L's diagonal.
fn assert_factors(factor: &Factor, a: &[f32], n: usize) {
    let rows = factor.rows();
    for i in 0..rows.len() {
        for j in 0..=i {
            let product: f64 = (0..=j).map(|k| factor.at(i, k) * factor.at(j, k)).sum();
            let expected = f64::from(a[rows[i] * n + rows[j]]);
            assert!(
                (product - expected).abs() <= 1e-12 * (1.0 + expected.abs()),
                "(L L^T)[{i}][{j}] = {product}, A = {expected}"
            );
        }
        assert_eq!(factor.inv[i], 1.0 / factor.at(i, i));
    }
}

/// Every row of 0..n, shuffled.
fn shuffled_rows(rng: &mut Lcg, n: usize) -> Vec<usize> {
    let mut rows: Vec<usize> = (0..n).collect();
    for k in (1..n).rev() {
        rows.swap(k, rng.below(k as u32 + 1) as usize);
    }
    rows
}

#[test]
fn a_factor_built_in_steps_reproduces_a() {
    let mut rng = Lcg(61);
    let a = sparse_spd(&mut rng, N);
    let matrix = Dense::new(cpu(), N, &a).unwrap();
    let rows = shuffled_rows(&mut rng, N);
    let mut factor = Factor::new(cpu(), N).unwrap();
    factor_rows(&mut factor, &matrix, &rows[..25]).unwrap();
    assert_factors(&factor, &a, N);
    extend_rows(&mut factor, &matrix, &rows[25..70]).unwrap();
    extend_rows(&mut factor, &matrix, &rows[70..]).unwrap();
    assert_factors(&factor, &a, N);
}

#[test]
fn a_removal_matches_the_factor_of_the_smaller_set() {
    let mut rng = Lcg(62);
    let a = sparse_spd(&mut rng, N);
    let matrix = Dense::new(cpu(), N, &a).unwrap();
    let rows = shuffled_rows(&mut rng, N);
    let mut factor = Factor::new(cpu(), N).unwrap();
    factor_rows(&mut factor, &matrix, &rows[..80]).unwrap();
    for position in [0, 41, 77, 17, 3] {
        remove_at(&mut factor, position);
        let mut fresh = Factor::new(cpu(), N).unwrap();
        factor_rows(&mut fresh, &matrix, factor.rows()).unwrap();
        for i in 0..factor.rows().len() {
            for j in 0..=i {
                let (ours, expected) = (factor.at(i, j), fresh.at(i, j));
                assert!(
                    (ours - expected).abs() <= 1e-10 * (1.0 + expected.abs()),
                    "after removing {position}: L[{i}][{j}] = {ours}, fresh {expected}"
                );
            }
        }
    }
    // The tiles after a removal are rebuilt on the next extension.
    extend_rows(&mut factor, &matrix, &rows[80..]).unwrap();
    assert_factors(&factor, &a, N);
}

#[test]
fn substitution_solves_the_factored_system() {
    let mut rng = Lcg(63);
    let a = sparse_spd(&mut rng, N);
    let matrix = Dense::new(cpu(), N, &a).unwrap();
    let rows = shuffled_rows(&mut rng, N);
    let mut factor = Factor::new(cpu(), N).unwrap();
    factor_rows(&mut factor, &matrix, &rows[..70]).unwrap();
    let rhs: Vec<f64> = (0..70).map(|_| f64::from(rng.value())).collect();
    let mut y = rhs.clone();
    substitute(&factor, &mut y);
    for (i, &row) in rows[..70].iter().enumerate() {
        let product: f64 = rows[..70]
            .iter()
            .zip(&y)
            .map(|(&col, &y)| f64::from(a[row * N + col]) * y)
            .sum();
        assert!(
            (product - rhs[i]).abs() <= 1e-9 * (1.0 + rhs[i].abs()),
            "row {row}: {product} vs {}",
            rhs[i]
        );
    }
}

#[test]
fn a_matrix_that_is_not_positive_definite_is_refused() {
    let mut rng = Lcg(64);
    let mut a = sparse_spd(&mut rng, 8);
    a[3 * 8 + 3] = -1.0;
    let matrix = Dense::new(cpu(), 8, &a).unwrap();
    let mut factor = Factor::new(cpu(), 8).unwrap();
    assert!(factor_rows(&mut factor, &matrix, &[0, 1, 2]).is_ok());
    assert!(factor_rows(&mut factor, &matrix, &[0, 1, 2, 3, 4]).is_err());
}

// L grows with the capacity squared: a size whose buffers cannot exist is refused, never an abort. The first
// size overflows the count, the second the allocator's byte limit, the third asks the system for 8 TiB.
#[test]
fn a_factor_too_large_for_memory_is_refused() {
    for capacity in [1 << 40, 1 << 30, 1 << 20] {
        assert!(Factor::new(cpu(), capacity).is_err(), "capacity {capacity}");
    }
}
