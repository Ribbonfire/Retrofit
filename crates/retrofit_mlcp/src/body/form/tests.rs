use super::*;
use crate::jform::{Block, GAME_CFM};
use crate::test_support::{InverseMass, Lcg, RandomJForm, Vectors};

const SEEDS: [(u64, usize, u32); 6] = [
    (1, 3, 2),
    (2, 40, 6),
    (3, 120, 20),
    (4, 200, 3),
    (5, 90, 90),
    (6, 60, 30),
];

/// The six value lanes of J-form row `k` in `rows`, in f64.
fn row(rows: &[f32], k: usize) -> Vec6 {
    lanes(&rows[k * JROW..])
}

/// A in f64 straight from the J-form: `A[i][j]` = the sum over the bodies rows i and j share of JinvM_i . J_j,
/// plus cfm on the diagonal.
fn reference(case: &RandomJForm, cfm: f64) -> Vec<f64> {
    let mut sides: Vec<Vec<(usize, usize)>> = vec![Vec::new(); case.n];
    for block in &case.blocks {
        for (side, body) in [block.body_a, block.body_b].into_iter().enumerate() {
            let Ok(body) = usize::try_from(body) else {
                continue;
            };
            for r in 0..block.rows as usize {
                let k = 2 * block.row as usize + side * block.rows as usize + r;
                sides[block.row as usize + r].push((body, k));
            }
        }
    }
    let n = case.n;
    let mut a = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..n {
            let mut sum = if i == j { cfm } else { 0.0 };
            for &(bi, ki) in &sides[i] {
                for &(bj, kj) in &sides[j] {
                    if bi == bj {
                        sum += dot(&row(&case.jinvm, ki), &row(&case.j, kj));
                    }
                }
            }
            a[i * n + j] = sum;
        }
    }
    a
}

/// A's column j, as the form gives it through prepare and row_dot.
fn column(form: &mut BodyForm, j: usize) -> Vec<f64> {
    let n = form.n();
    let mut x = vec![0.0; n];
    x[j] = 1.0;
    form.prepare(&x);
    (0..n).map(|i| form.row_dot(i, &x)).collect()
}

/// Every element of the form against the reference, within 1e-5 of the larger of sqrt(A_ii A_jj) and cfm: the
/// reference reads the f32 JinvM rows, the form the W behind them.
fn assert_matches(form: &mut BodyForm, case: &RandomJForm, label: &str) {
    let n = case.n;
    assert_eq!(form.n(), n, "{label}");
    let a = reference(case, f64::from(GAME_CFM));
    for j in 0..n {
        let col = column(form, j);
        for i in 0..n {
            let expected = a[i * n + j];
            let scale = (a[i * n + i] * a[j * n + j]).sqrt();
            assert!(
                (col[i] - expected).abs() <= 1e-5 * scale,
                "{label}: A[{i}][{j}] {} vs {expected}",
                col[i]
            );
        }
        let diagonal = f64::from(form.diagonal(j));
        assert!(
            (diagonal - a[j * n + j]).abs() <= 1e-5 * a[j * n + j],
            "{label}: diagonal {j}"
        );
    }
}

fn built(case: &RandomJForm) -> BodyForm {
    let mut form = BodyForm::default();
    form.build(&case.form(), &Vectors::free(case.n).problem(), GAME_CFM)
        .unwrap();
    form
}

/// Bodies of `case` with at least `rows` J rows on them.
fn bodies_with_rows(case: &RandomJForm, rows: usize) -> Vec<usize> {
    (0..case.bodies)
        .filter(|&body| case.rows_of(body).len() >= rows)
        .collect()
}

#[test]
fn a_in_body_space_is_the_j_form_s_a() {
    for (seed, constraints, bodies) in SEEDS {
        let case = RandomJForm::new(seed, constraints, bodies);
        assert_matches(&mut built(&case), &case, &format!("seed {seed}"));
    }
}

#[test]
fn row_dot_is_a_times_x() {
    for (seed, constraints, bodies) in SEEDS {
        let case = RandomJForm::new(seed, constraints, bodies);
        let mut form = built(&case);
        let n = case.n;
        let a = reference(&case, f64::from(GAME_CFM));
        let mut rng = Lcg(seed ^ 0x5eed);
        let x: Vec<f64> = (0..n).map(|_| f64::from(rng.value())).collect();
        form.prepare(&x);
        for i in 0..n {
            let row = &a[i * n..(i + 1) * n];
            let expected: f64 = row.iter().zip(&x).map(|(a, x)| a * x).sum();
            let scale: f64 = row.iter().zip(&x).map(|(a, x)| (a * x).abs()).sum();
            let ours = form.row_dot(i, &x);
            assert!(
                (ours - expected).abs() <= 1e-5 * (scale + f64::from(GAME_CFM)),
                "seed {seed}: row {i}: {ours} vs {expected}"
            );
        }
    }
}

#[test]
fn one_row_on_one_body() {
    let blocks = [Block {
        row: 0,
        rows: 1,
        body_a: 0,
        body_b: -1,
    }];
    let mut rng = Lcg(31);
    let mass = InverseMass::random(&mut rng);
    let mut j = vec![0.0; 2 * JROW];
    for lane in LANES {
        j[lane] = rng.value() + 3.0;
    }
    let mut jinvm = vec![0.0; 2 * JROW];
    jinvm[..JROW].copy_from_slice(&mass.times(&j[..JROW]));
    let case = RandomJForm {
        n: 1,
        j,
        jinvm,
        blocks: blocks.to_vec(),
        bodies: 1,
    };
    assert_matches(&mut built(&case), &case, "one row");
}

#[test]
fn a_body_that_does_not_move_drops_out() {
    let mut case = RandomJForm::new(3, 120, 20);
    let still = bodies_with_rows(&case, 1);
    for &body in still.iter().take(4) {
        case.set_inverse_mass(body, InverseMass::STATIC);
    }
    assert_matches(&mut built(&case), &case, "static bodies");
    // Every body still: A is cfm I.
    for body in 0..case.bodies {
        case.set_inverse_mass(body, InverseMass::STATIC);
    }
    let mut form = built(&case);
    for i in 0..case.n {
        assert_eq!(form.diagonal(i), GAME_CFM);
        let col = column(&mut form, i);
        for (k, &value) in col.iter().enumerate() {
            let expected = if k == i { f64::from(GAME_CFM) } else { 0.0 };
            assert_eq!(value, expected, "A[{k}][{i}]");
        }
    }
}

#[test]
fn a_body_with_locked_directions_is_restricted_to_its_range() {
    let linear_only = InverseMass {
        linear: 0.8,
        angular: [[0.0; 3]; 3],
    };
    let one_axis_locked = InverseMass {
        linear: 1.2,
        angular: [[1.4, 0.0, 0.1], [0.0, 0.0, 0.0], [0.1, 0.0, 0.9]],
    };
    let rotation_only = InverseMass {
        linear: 0.0,
        ..one_axis_locked
    };
    // Bodies with eight rows or more take the identity basis first, bodies with one to three the eigenvector one;
    // the first case has many of the former, the second (as many bodies as constraints) many of the latter.
    for (seed, constraints, bodies, rows) in [(3, 120, 20, 8..usize::MAX), (5, 90, 90, 1..4)] {
        let mut case = RandomJForm::new(seed, constraints, bodies);
        let chosen: Vec<usize> = (0..case.bodies)
            .filter(|&body| rows.contains(&case.rows_of(body).len()))
            .collect();
        assert!(
            chosen.len() >= 3,
            "seed {seed}: {} bodies with {rows:?} rows",
            chosen.len()
        );
        for (&body, mass) in chosen
            .iter()
            .zip([linear_only, one_axis_locked, rotation_only])
        {
            case.set_inverse_mass(body, mass);
        }
        assert_matches(
            &mut built(&case),
            &case,
            &format!("seed {seed}: locked directions"),
        );
    }
}

#[test]
fn a_mass_matrix_with_a_negative_direction_is_refused() {
    let mut case = RandomJForm::new(3, 120, 20);
    let body = bodies_with_rows(&case, 8)[0];
    let mut rng = Lcg(32);
    let negative = InverseMass {
        linear: -0.5,
        ..InverseMass::random(&mut rng)
    };
    case.set_inverse_mass(body, negative);
    let mut form = built(&RandomJForm::new(3, 120, 20));
    assert_eq!(
        form.build(&case.form(), &Vectors::free(case.n).problem(), GAME_CFM),
        Err(BodyFormError::NotSemiDefinite { body })
    );
    assert_eq!(form.n(), 0, "a failed build leaves no matrix");
}

#[test]
fn a_value_that_is_not_finite_is_refused() {
    let mut case = RandomJForm::new(2, 40, 6);
    let body = bodies_with_rows(&case, 1)[0];
    let k = case.rows_of(body)[0];
    case.j[k * JROW + 5] = f32::NAN;
    let mut form = BodyForm::default();
    assert_eq!(
        form.build(&case.form(), &Vectors::free(case.n).problem(), GAME_CFM),
        Err(BodyFormError::NonFinite { body })
    );
    let mut case = RandomJForm::new(2, 40, 6);
    case.jinvm[k * JROW + 1] = f32::INFINITY;
    assert_eq!(
        form.build(&case.form(), &Vectors::free(case.n).problem(), GAME_CFM),
        Err(BodyFormError::NonFinite { body })
    );
}

#[test]
fn bodies_far_up_the_pool_are_numbered_among_the_named_ones() {
    let mut case = RandomJForm::new(2, 40, 6);
    for block in &mut case.blocks {
        for body in [&mut block.body_a, &mut block.body_b] {
            if *body >= 0 {
                *body = 5000 + 7 * *body;
            }
        }
    }
    case.bodies = 6000;
    let shifted = built(&case);
    assert_eq!(shifted.w.len(), built(&RandomJForm::new(2, 40, 6)).w.len());
    assert_matches(&mut built(&case), &case, "far up the pool");
    let body = bodies_with_rows(&case, 1)[0];
    let k = case.rows_of(body)[0];
    case.j[k * JROW + 2] = f32::NAN;
    assert_eq!(
        BodyForm::default().build(&case.form(), &Vectors::free(case.n).problem(), GAME_CFM),
        Err(BodyFormError::NonFinite { body }),
        "a refusal names the pool body"
    );
}

#[test]
fn the_form_is_reused_across_problems_of_different_sizes() {
    let big = RandomJForm::new(7, 150, 12);
    let small = RandomJForm::new(8, 4, 3);
    let mut fresh = built(&small);
    let reference: Vec<Vec<u64>> = (0..small.n)
        .map(|j| column(&mut fresh, j).iter().map(|v| v.to_bits()).collect())
        .collect();
    let mut form = built(&big);
    form.build(&small.form(), &Vectors::free(small.n).problem(), GAME_CFM)
        .unwrap();
    for (j, expected) in reference.iter().enumerate() {
        let bits: Vec<u64> = column(&mut form, j).iter().map(|v| v.to_bits()).collect();
        assert_eq!(&bits, expected, "column {j}");
    }
}

#[test]
fn a_problem_of_another_size_is_refused() {
    let case = RandomJForm::new(2, 40, 6);
    let mut form = built(&case);
    assert_eq!(
        form.build(&case.form(), &Vectors::free(case.n + 1).problem(), GAME_CFM),
        Err(BodyFormError::SizeMismatch {
            form: case.n,
            problem: case.n + 1
        })
    );
    assert_eq!(form.n(), 0, "a failed build leaves no matrix");
}

#[test]
fn a_cfm_that_is_not_positive_is_refused() {
    let case = RandomJForm::new(2, 40, 6);
    let vectors = Vectors::free(case.n);
    let mut form = BodyForm::default();
    for cfm in [0.0, -0.0, -1e-6, f32::NAN, f32::INFINITY] {
        assert_eq!(
            form.build(&case.form(), &vectors.problem(), cfm),
            Err(BodyFormError::CfmNotPositive),
            "cfm {cfm}"
        );
    }
    assert!(form.build(&case.form(), &vectors.problem(), 1e-9).is_ok());
}
