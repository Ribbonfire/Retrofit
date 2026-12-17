use super::*;
use crate::test_support::{Lcg, RandomJForm};

impl RandomJForm {
    fn rebuilt(&self, scratch: &mut JScratch) -> Vec<f32> {
        let mut a = vec![f32::NAN; self.n * self.n];
        scratch
            .rebuild_dense(&self.form(), GAME_CFM, &mut a)
            .unwrap();
        a
    }
}

const SEEDS: [(u64, usize, u32); 5] = [
    (1, 3, 2),
    (2, 40, 6),
    (3, 120, 20),
    (4, 200, 3),
    (5, 90, 90),
];

#[test]
fn every_element_on_demand_equals_the_rebuilt_matrix_bit_for_bit() {
    let mut scratch = JScratch::default();
    for (seed, constraints, bodies) in SEEDS {
        let problem = RandomJForm::new(seed, constraints, bodies);
        let a = problem.rebuilt(&mut scratch);
        let mut matrix_scratch = JScratch::default();
        let matrix = matrix_scratch.matrix(problem.form(), GAME_CFM);
        for i in 0..problem.n {
            for j in 0..problem.n {
                let (ours, rebuilt) = (matrix.element(i, j), a[i * problem.n + j]);
                assert_eq!(
                    ours.to_bits(),
                    rebuilt.to_bits(),
                    "seed {seed}: A[{i}][{j}] {ours} vs {rebuilt}"
                );
            }
        }
    }
}

#[test]
fn the_rebuilt_matrix_is_symmetric_finite_and_carries_cfm() {
    let mut scratch = JScratch::default();
    for (seed, constraints, bodies) in SEEDS {
        let problem = RandomJForm::new(seed, constraints, bodies);
        let n = problem.n;
        let a = problem.rebuilt(&mut scratch);
        assert!(
            a.iter().all(|v| v.is_finite()),
            "seed {seed}: padding leaked"
        );
        for i in 0..n {
            for j in 0..i {
                assert_eq!(a[i * n + j].to_bits(), a[j * n + i].to_bits());
            }
        }
        let mut no_cfm = vec![0.0; n * n];
        scratch
            .rebuild_dense(&problem.form(), 0.0, &mut no_cfm)
            .unwrap();
        for i in 0..n {
            assert_eq!(a[i * n + i], no_cfm[i * n + i] + GAME_CFM);
        }
    }
}

#[test]
fn the_six_terms_add_in_the_games_order() {
    // ((p0 + p2) + p1) + (p4 + (p5 + p6)): the large terms cancel before the 1 is added. In source order
    // (p0 + p1) + p2 the 1 would be lost against 1e8.
    let lhs = [1e8, 1.0, -1e8, f32::NAN, 0.0, 0.0, 0.0, f32::NAN];
    let rhs = [1.0, 1.0, 1.0, f32::NAN, 0.0, 0.0, 0.0, f32::NAN];
    assert_eq!(dot6(&lhs, &rhs), 1.0);
    let lhs = [0.0, 0.0, 0.0, 0.0, 1.0, 1e8, -1e8, 0.0];
    assert_eq!(dot6(&lhs, &rhs.map(|_| 1.0)), 1.0);
}

#[test]
fn a_negative_zero_sum_leaves_an_element_positive_zero() {
    // Two one-row constraints on body 0. Every product of the cross term is -0.0, so its sum is -0.0, which
    // addElem skips: A[1][0] stays +0.0. Setting it instead would give -0.0.
    let blocks = [
        Block {
            row: 0,
            rows: 1,
            body_a: 0,
            body_b: -1,
        },
        Block {
            row: 1,
            rows: 1,
            body_a: 0,
            body_b: -1,
        },
    ];
    let j = vec![0.0; 4 * JROW];
    let jinvm = vec![-1.0; 4 * JROW];
    let form = JForm::new(2, &j, &jinvm, &blocks, 1).unwrap();
    assert_eq!(
        dot6(form.jinvm_row(1, 0, 0), form.j_row(0, 0, 0)).to_bits(),
        (-0.0f32).to_bits()
    );
    let mut scratch = JScratch::default();
    let mut a = vec![f32::NAN; 4];
    scratch.rebuild_dense(&form, GAME_CFM, &mut a).unwrap();
    assert_eq!(a[2].to_bits(), 0, "A[1][0]");
    assert_eq!(a[1].to_bits(), 0, "A[0][1]");
    let matrix = scratch.matrix(form, GAME_CFM);
    assert_eq!(matrix.element(1, 0).to_bits(), 0);
    assert_eq!(matrix.element(0, 1).to_bits(), 0);
}

#[test]
fn row_dot_is_a_times_x() {
    let mut scratch = JScratch::default();
    for (seed, constraints, bodies) in SEEDS {
        let problem = RandomJForm::new(seed, constraints, bodies);
        let n = problem.n;
        let a = problem.rebuilt(&mut scratch);
        let mut rng = Lcg(seed ^ 0x5eed);
        let x: Vec<f64> = (0..n).map(|_| f64::from(rng.value())).collect();
        let mut matrix = scratch.matrix(problem.form(), GAME_CFM);
        matrix.prepare(&x);
        for i in 0..n {
            let row = &a[i * n..(i + 1) * n];
            let dense: f64 = row.iter().zip(&x).map(|(&a, &x)| f64::from(a) * x).sum();
            let scale: f64 = row
                .iter()
                .zip(&x)
                .map(|(&a, &x)| (f64::from(a) * x).abs())
                .sum();
            let ours = matrix.row_dot(i, &x);
            // The J path skips A's rounding to f32, so the two agree to f32 precision, not bit for bit.
            assert!(
                (ours - dense).abs() <= 1e-5 * (scale + 1.0),
                "seed {seed}: row {i}: {ours} vs {dense}"
            );
        }
    }
}

#[test]
fn gather_and_subtract_row_read_the_elements_bit_for_bit() {
    let mut scratch = JScratch::default();
    for (seed, constraints, bodies) in SEEDS {
        let problem = RandomJForm::new(seed, constraints, bodies);
        let n = problem.n;
        let mut rng = Lcg(seed ^ 0x9a7);
        // The factor's sets come in any order: entering rows are appended, removals close gaps. Every row
        // goes in, in a shuffled order with ascending runs left in.
        let mut cols: Vec<usize> = (0..n).collect();
        for k in (1..n).rev() {
            if rng.below(3) == 0 {
                cols.swap(k, rng.below(k as u32 + 1) as usize);
            }
        }
        let matrix = scratch.matrix(problem.form(), GAME_CFM);
        let mut out = vec![f64::NAN; n];
        for i in 0..n {
            matrix.gather(i, &cols, &mut out);
            for (k, &col) in cols.iter().enumerate() {
                assert_eq!(
                    out[k].to_bits(),
                    f64::from(matrix.element(i, col)).to_bits(),
                    "seed {seed}: A[{i}][{col}]"
                );
            }
            let x_i = f64::from(rng.value());
            let mut rhs = vec![1.0; n];
            matrix.subtract_row(i, &cols, x_i, &mut rhs);
            for (k, &col) in cols.iter().enumerate() {
                let expected = 1.0 - f64::from(matrix.element(i, col)) * x_i;
                assert_eq!(rhs[k].to_bits(), expected.to_bits());
            }
        }
        assert_eq!(matrix.n(), n);
        assert_eq!(matrix.diagonal(0).to_bits(), matrix.element(0, 0).to_bits());
    }
}

#[test]
fn the_scratch_is_reused_across_problems_of_different_sizes() {
    let mut scratch = JScratch::default();
    let big = RandomJForm::new(7, 150, 12);
    let small = RandomJForm::new(8, 4, 3);
    let bits = |a: &[f32]| a.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    let reference = small.rebuilt(&mut JScratch::default());
    let _ = big.rebuilt(&mut scratch);
    assert_eq!(bits(&small.rebuilt(&mut scratch)), bits(&reference));
    let _ = scratch.matrix(big.form(), GAME_CFM);
    let matrix = scratch.matrix(small.form(), GAME_CFM);
    for i in 0..small.n {
        for j in 0..small.n {
            assert_eq!(
                matrix.element(i, j).to_bits(),
                reference[i * small.n + j].to_bits()
            );
        }
    }
}

#[test]
fn the_cfm_is_the_games_division() {
    assert_eq!(GAME_CFM.to_bits(), (1e-5_f32 / 0.025_f32).to_bits());
}

#[test]
fn malformed_j_forms_are_refused() {
    let block = |row, rows, body_a, body_b| Block {
        row,
        rows,
        body_a,
        body_b,
    };
    let rows = vec![0.0; 2 * 4 * JROW];
    let check = |n, blocks: &[Block], len: usize| {
        JForm::new(n, &rows[..len], &rows[..len], blocks, 2).err()
    };
    let full = rows.len();
    assert_eq!(check(0, &[], full), Some(JFormError::NoRows));
    let too_many = u32::MAX as usize + 1;
    assert_eq!(
        check(too_many, &[], full),
        Some(JFormError::TooManyRows { n: too_many })
    );
    assert_eq!(
        check(4, &[block(0, 4, 0, -1)], full - 1),
        Some(JFormError::RowsShort {
            needed: full,
            j: full - 1,
            jinvm: full - 1
        })
    );
    assert_eq!(
        check(4, &[block(0, 2, 0, 1), block(3, 1, 0, 1)], full),
        Some(JFormError::BlockStart {
            block: 1,
            expected: 2,
            found: 3
        })
    );
    assert_eq!(
        check(4, &[block(0, 0, 0, 1)], full),
        Some(JFormError::EmptyBlock { block: 0 })
    );
    assert_eq!(
        check(4, &[block(0, 3, 0, 1), block(3, 2, 0, 1)], full),
        Some(JFormError::BlockOverrun { block: 1 })
    );
    assert_eq!(
        check(4, &[block(0, 3, 0, 1)], full),
        Some(JFormError::RowsUncovered { covered: 3, n: 4 })
    );
    assert_eq!(
        check(4, &[block(0, 4, -2, 1)], full),
        Some(JFormError::BadBody {
            block: 0,
            body: -2,
            bodies: 2
        })
    );
    // An id past the body pool would size the per-body buffers by it: i32::MAX would ask for ~96 GiB.
    assert_eq!(
        check(4, &[block(0, 1, 0, 1), block(1, 3, i32::MAX, -1)], full),
        Some(JFormError::BadBody {
            block: 1,
            body: i32::MAX,
            bodies: 2
        })
    );
    assert_eq!(
        check(4, &[block(0, 4, 0, 2)], full),
        Some(JFormError::BadBody {
            block: 0,
            body: 2,
            bodies: 2
        })
    );
    assert_eq!(
        check(4, &[block(0, 4, 1, 1)], full),
        Some(JFormError::SameBody { block: 0, body: 1 })
    );
    assert_eq!(check(4, &[block(0, 4, -1, -1)], full), None);
    let one_block = [block(0, 4, 0, 1)];
    let form = JForm::new(4, &rows, &rows, &one_block, 2).unwrap();
    assert_eq!(
        JScratch::default().rebuild_dense(&form, GAME_CFM, &mut [0.0; 15]),
        Err(JFormError::MatrixSize {
            needed: 16,
            found: 15
        })
    );
}
