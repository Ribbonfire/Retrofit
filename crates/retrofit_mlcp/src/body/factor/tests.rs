use super::*;
use crate::jform::GAME_CFM;
use crate::test_support::{InverseMass, Lcg, RandomJForm, Vectors};

const CASES: [(u64, usize, u32); 5] = [
    (1, 3, 2),
    (2, 40, 6),
    (3, 120, 20),
    (5, 90, 90),
    (6, 60, 30),
];

fn form_of(case: &RandomJForm, vectors: &Vectors) -> BodyForm {
    let mut form = BodyForm::default();
    form.build(&case.form(), &vectors.problem(), GAME_CFM)
        .unwrap();
    form
}

/// About half of `n` rows, in random order.
fn random_set(rng: &mut Lcg, n: usize) -> Vec<usize> {
    let mut rows: Vec<usize> = (0..n).filter(|_| rng.below(2) == 0).collect();
    for k in (1..rows.len()).rev() {
        rows.swap(k, rng.below(k as u32 + 1) as usize);
    }
    rows
}

/// A_SS in f64 from the form, column by column through prepare and row_dot.
fn dense_block(form: &mut BodyForm, rows: &[usize]) -> Vec<f64> {
    let m = rows.len();
    let mut a = vec![0.0; m * m];
    let mut x = vec![0.0; form.n()];
    for (c, &j) in rows.iter().enumerate() {
        x[j] = 1.0;
        form.prepare(&x);
        for (r, &i) in rows.iter().enumerate() {
            a[r * m + c] = form.row_dot(i, &x);
        }
        x[j] = 0.0;
    }
    a
}

/// x with `a x = b` (a m x m, symmetric positive definite) by a dense f64 Cholesky.
fn dense_solve(a: &[f64], m: usize, b: &[f64]) -> Vec<f64> {
    let mut l = vec![0.0; m * m];
    for j in 0..m {
        let s = a[j * m + j] - (0..j).map(|k| l[j * m + k] * l[j * m + k]).sum::<f64>();
        assert!(s > 0.0, "A_SS is positive definite");
        l[j * m + j] = s.sqrt();
        for i in j + 1..m {
            let dot: f64 = (0..j).map(|k| l[i * m + k] * l[j * m + k]).sum();
            l[i * m + j] = (a[i * m + j] - dot) / l[j * m + j];
        }
    }
    let mut y = b.to_vec();
    for i in 0..m {
        let dot: f64 = (0..i).map(|k| l[i * m + k] * y[k]).sum();
        y[i] = (y[i] - dot) / l[i * m + i];
    }
    for i in (0..m).rev() {
        let dot: f64 = (i + 1..m).map(|k| l[k * m + i] * y[k]).sum();
        y[i] = (y[i] - dot) / l[i * m + i];
    }
    y
}

/// The factor's answer to `A_SS x = rhs` against the dense one, within 1e-9 of the larger of max |x| and
/// max |rhs| / cfm (Woodbury divides the difference r - K u by cfm).
fn assert_solves(form: &mut BodyForm, factor: &mut BodyFactor, rng: &mut Lcg, label: &str) {
    let rows = factor.rows().to_vec();
    let rhs: Vec<f64> = rows.iter().map(|_| f64::from(rng.value())).collect();
    let mut ours = rhs.clone();
    factor.substitute(form, &mut ours);
    let expected = dense_solve(&dense_block(form, &rows), rows.len(), &rhs);
    let largest = |v: &[f64]| v.iter().fold(0.0, |m: f64, x| m.max(x.abs()));
    let scale = largest(&expected).max(largest(&rhs) / f64::from(GAME_CFM));
    for (pos, (x, e)) in ours.iter().zip(&expected).enumerate() {
        assert!(
            (x - e).abs() <= 1e-9 * scale,
            "{label}: x[{pos}] {x} vs {e}"
        );
    }
}

#[test]
fn substitute_solves_the_set_system() {
    for (seed, constraints, bodies) in CASES {
        let case = RandomJForm::new(seed, constraints, bodies);
        let vectors = Vectors::free(case.n);
        let mut form = form_of(&case, &vectors);
        let mut rng = Lcg(seed ^ 0xfac7);
        let mut factor = BodyFactor::default();
        for round in 0..3 {
            let set = random_set(&mut rng, case.n);
            factor.factor(&form, &set).unwrap();
            assert_eq!(factor.rows(), &set[..]);
            assert_solves(
                &mut form,
                &mut factor,
                &mut rng,
                &format!("seed {seed}, round {round}"),
            );
        }
    }
}

#[test]
fn bodies_that_do_not_move_or_have_locked_directions_solve_too() {
    let mut case = RandomJForm::new(3, 120, 20);
    let locked = InverseMass {
        linear: 1.2,
        angular: [[1.4, 0.0, 0.1], [0.0, 0.0, 0.0], [0.1, 0.0, 0.9]],
    };
    let rotation_only = InverseMass {
        linear: 0.0,
        ..locked
    };
    for (body, mass) in [
        (0, InverseMass::STATIC),
        (1, InverseMass::STATIC),
        (2, locked),
        (3, rotation_only),
    ] {
        case.set_inverse_mass(body, mass);
    }
    let vectors = Vectors::free(case.n);
    let mut form = form_of(&case, &vectors);
    let mut rng = Lcg(41);
    let mut factor = BodyFactor::default();
    for round in 0..3 {
        factor.factor(&form, &random_set(&mut rng, case.n)).unwrap();
        assert_solves(&mut form, &mut factor, &mut rng, &format!("round {round}"));
    }
}

/// After every set change the partial refactor holds the bits a factor from scratch over the same rows has.
#[test]
fn a_partial_refactor_gives_the_bits_of_a_fresh_factor() {
    for (seed, constraints, bodies) in CASES {
        let case = RandomJForm::new(seed, constraints, bodies);
        let vectors = Vectors::free(case.n);
        let form = form_of(&case, &vectors);
        let mut rng = Lcg(seed ^ 0x9a27);
        let mut partial = BodyFactor::default();
        partial
            .factor(&form, &random_set(&mut rng, case.n))
            .unwrap();
        for change in 0..20 {
            let positions: Vec<usize> = (0..partial.rows().len())
                .filter(|_| rng.below(5) == 0)
                .collect();
            for &position in positions.iter().rev() {
                partial.remove(position);
            }
            let in_set: Vec<bool> = (0..case.n).map(|i| partial.rows().contains(&i)).collect();
            let entering: Vec<usize> = (0..case.n)
                .filter(|&i| !in_set[i] && rng.below(6) == 0)
                .collect();
            partial.extend(&form, &entering).unwrap();
            let mut fresh = BodyFactor::default();
            fresh.factor(&form, partial.rows()).unwrap();
            let label = format!("seed {seed}, change {change}");
            let bits = |blocks: &[Mat6]| -> Vec<u64> {
                blocks
                    .iter()
                    .flatten()
                    .flatten()
                    .map(|v| v.to_bits())
                    .collect()
            };
            assert_eq!(bits(&partial.l), bits(&fresh.l), "{label}: L");
            let inverse_bits =
                |inv: &[Vec6]| -> Vec<u64> { inv.iter().flatten().map(|v| v.to_bits()).collect() };
            assert_eq!(
                inverse_bits(&partial.inv),
                inverse_bits(&fresh.inv),
                "{label}"
            );
            let rhs: Vec<f64> = partial
                .rows()
                .iter()
                .map(|_| f64::from(rng.value()))
                .collect();
            let (mut a, mut b) = (rhs.clone(), rhs);
            partial.substitute(&form, &mut a);
            fresh.substitute(&form, &mut b);
            assert_eq!(
                a.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                b.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                "{label}: x"
            );
        }
    }
}

#[test]
fn removals_keep_positions_until_the_next_extend() {
    let case = RandomJForm::new(2, 40, 6);
    let vectors = Vectors::free(case.n);
    let form = form_of(&case, &vectors);
    let mut factor = BodyFactor::default();
    factor.factor(&form, &[5, 1, 9, 3]).unwrap();
    factor.remove(3);
    factor.remove(1);
    assert_eq!(
        factor.rows(),
        &[5, 1, 9, 3],
        "nothing moves before the extend"
    );
    factor.extend(&form, &[7]).unwrap();
    assert_eq!(factor.rows(), &[5, 9, 7]);
    factor.remove(0);
    factor.extend(&form, &[]).unwrap();
    assert_eq!(
        factor.rows(),
        &[9, 7],
        "a removal alone compacts on an empty extend"
    );
}

#[test]
fn an_empty_set_solves_nothing() {
    let case = RandomJForm::new(2, 40, 6);
    let vectors = Vectors::free(case.n);
    let mut form = form_of(&case, &vectors);
    let mut factor = BodyFactor::default();
    factor.factor(&form, &[]).unwrap();
    factor.substitute(&form, &mut []);
    factor.extend(&form, &[4, 2]).unwrap();
    factor.remove(1);
    factor.remove(0);
    factor.extend(&form, &[]).unwrap();
    assert!(factor.rows().is_empty());
    factor.substitute(&form, &mut []);
    factor.extend(&form, &[6]).unwrap();
    assert_solves(&mut form, &mut factor, &mut Lcg(42), "after emptying");
}

#[test]
fn a_factor_reused_for_a_smaller_problem_matches_a_fresh_one() {
    let (big, small) = (RandomJForm::new(3, 120, 20), RandomJForm::new(2, 40, 6));
    let (big_vectors, small_vectors) = (Vectors::free(big.n), Vectors::free(small.n));
    let (big_form, small_form) = (form_of(&big, &big_vectors), form_of(&small, &small_vectors));
    let mut rng = Lcg(43);
    let mut reused = BodyFactor::default();
    reused
        .factor(&big_form, &random_set(&mut rng, big.n))
        .unwrap();
    let set = random_set(&mut rng, small.n);
    reused.factor(&small_form, &set).unwrap();
    let mut fresh = BodyFactor::default();
    fresh.factor(&small_form, &set).unwrap();
    let rhs: Vec<f64> = set.iter().map(|_| f64::from(rng.value())).collect();
    let (mut a, mut b) = (rhs.clone(), rhs);
    reused.substitute(&small_form, &mut a);
    fresh.substitute(&small_form, &mut b);
    assert_eq!(
        a.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        b.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "a row the pattern leaves out enters the set")]
fn a_row_the_pattern_leaves_out_is_caught_in_debug_builds() {
    let case = RandomJForm::new(2, 40, 6);
    let mut vectors = Vectors::free(case.n);
    vectors.b[4] = f32::INFINITY;
    let form = form_of(&case, &vectors);
    let mut factor = BodyFactor::default();
    let _ = factor.factor(&form, &[4]);
}
