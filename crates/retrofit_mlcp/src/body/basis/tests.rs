use super::*;
use crate::body::mat6::IDENTITY;
use crate::test_support::Lcg;

fn random_vector(rng: &mut Lcg) -> Vec6 {
    std::array::from_fn(|_| f64::from(rng.value()))
}

/// `count` rows mixing `span` random directions, so J^T J has rank `span` (at most).
fn rows_in_span(rng: &mut Lcg, count: usize, span: usize) -> Vec<Vec6> {
    let directions: Vec<Vec6> = (0..span).map(|_| random_vector(rng)).collect();
    (0..count)
        .map(|_| {
            let mix: Vec<f64> = (0..span).map(|_| f64::from(rng.value()) + 2.0).collect();
            std::array::from_fn(|p| directions.iter().zip(&mix).map(|(d, m)| d[p] * m).sum())
        })
        .collect()
}

/// V diag(values) V^T for an orthonormal V of Jacobi's.
fn with_eigenvalues(rng: &mut Lcg, values: Vec6) -> Mat6 {
    let b: Mat6 = std::array::from_fn(|_| random_vector(rng));
    let sym: Mat6 = std::array::from_fn(|i| std::array::from_fn(|j| b[i][j] + b[j][i]));
    let (_, v) = mat6::jacobi(sym);
    std::array::from_fn(|i| {
        std::array::from_fn(|j| (0..6).map(|k| v[i][k] * values[k] * v[j][k]).sum())
    })
}

/// The sums the body form takes for `rows` on a body with inverse mass `w`: J^T J and G^T J with G = J W.
fn sums(rows: &[Vec6], w: &Mat6) -> (Mat6, Mat6) {
    let mut jtj = ZERO;
    let mut gtj = ZERO;
    for j in rows {
        let g: Vec6 = std::array::from_fn(|p| dot(&w[p], j));
        for p in 0..6 {
            for q in 0..6 {
                jtj[p][q] += j[p] * j[q];
                gtj[p][q] += g[p] * j[q];
            }
        }
    }
    (jtj, gtj)
}

fn moving(found: Result<Option<Basis>, BasisError>) -> Basis {
    match found {
        Ok(Some(basis)) => basis,
        other => panic!("expected a moving body, got {other:?}"),
    }
}

/// K_i W~ K_j^T against J_i W J_j^T for every pair of rows, within `tolerance` of |J_i| |J_j| max |W|.
fn assert_reproduces(rows: &[Vec6], w: &Mat6, basis: &Basis, tolerance: f64) {
    let k: Vec<Vec6> = rows
        .iter()
        .map(|j| match &basis.q {
            None => *j,
            Some(q) => std::array::from_fn(|c| dot(&q[c], j)),
        })
        .collect();
    let largest = w.iter().flatten().fold(0.0, |m: f64, v| m.max(v.abs()));
    for (a, (ja, ka)) in rows.iter().zip(&k).enumerate() {
        let wja: Vec6 = std::array::from_fn(|p| dot(&w[p], ja));
        let wka: Vec6 = std::array::from_fn(|p| dot(&basis.w[p], ka));
        for (b, (jb, kb)) in rows.iter().zip(&k).enumerate() {
            let (expected, ours) = (dot(jb, &wja), dot(kb, &wka));
            let scale = dot(ja, ja).sqrt() * dot(jb, jb).sqrt() * largest;
            assert!(
                (expected - ours).abs() <= tolerance * scale,
                "rows {a}, {b}: {ours} vs {expected}"
            );
        }
    }
}

/// The directions a basis holds: its nonzero rows, all leading.
fn directions(basis: &Basis) -> usize {
    match &basis.q {
        None => 6,
        Some(q) => q
            .iter()
            .take_while(|row| row.iter().any(|&v| v != 0.0))
            .count(),
    }
}

fn assert_padded(basis: &Basis) {
    let d = directions(basis);
    if let Some(q) = &basis.q {
        assert!(
            q[d..].iter().flatten().all(|&v| v == 0.0),
            "basis rows past {d}"
        );
    }
    for (name, matrix) in [("W~", &basis.w), ("M~", &basis.m)] {
        for (c, (row, identity)) in matrix.iter().zip(&IDENTITY).enumerate() {
            for (e, (&value, &expected)) in row.iter().zip(identity).enumerate() {
                if c >= d || e >= d {
                    assert_eq!(value, expected, "{name}[{c}][{e}] past {d}");
                }
            }
        }
    }
}

/// W~ M~ = I, within `tolerance` of max |W~| max |M~|.
fn assert_inverse(basis: &Basis, tolerance: f64) {
    let largest = |m: &Mat6| m.iter().flatten().fold(0.0, |s: f64, v| s.max(v.abs()));
    let scale = largest(&basis.w) * largest(&basis.m);
    for (c, row) in basis.w.iter().enumerate() {
        for e in 0..6 {
            let product: f64 = row.iter().zip(&basis.m).map(|(w, m)| w * m[e]).sum();
            let expected = if c == e { 1.0 } else { 0.0 };
            assert!(
                (product - expected).abs() <= tolerance * scale,
                "(W~ M~)[{c}][{e}] = {product}"
            );
        }
    }
}

#[test]
fn rows_that_span_every_direction_keep_the_lanes_and_give_w_itself() {
    let mut rng = Lcg(21);
    let w = with_eigenvalues(&mut rng, [2.0, 1.5, 1.0, 0.7, 0.4, 0.1]);
    let rows = rows_in_span(&mut rng, 12, 6);
    let (jtj, gtj) = sums(&rows, &w);
    let basis = moving(find(&jtj, &gtj));
    assert!(basis.q.is_none(), "the identity basis");
    for (p, (ours, expected)) in basis.w.iter().zip(&w).enumerate() {
        for (q, (a, b)) in ours.iter().zip(expected).enumerate() {
            assert!((a - b).abs() < 1e-9, "W[{p}][{q}]");
        }
    }
    assert_reproduces(&rows, &w, &basis, 1e-9);
    assert_inverse(&basis, 1e-9);
}

#[test]
fn rows_in_fewer_directions_get_a_basis_of_their_span() {
    let mut rng = Lcg(22);
    let w = with_eigenvalues(&mut rng, [2.0, 1.5, 1.0, 0.7, 0.4, 0.1]);
    for (count, span) in [(1, 1), (3, 3), (12, 4), (8, 5)] {
        let rows = rows_in_span(&mut rng, count, span);
        let (jtj, gtj) = sums(&rows, &w);
        let basis = moving(find(&jtj, &gtj));
        assert!(
            basis.q.is_some(),
            "{count} rows in {span}: an eigenvector basis"
        );
        assert_eq!(directions(&basis), span, "{count} rows in {span}");
        assert_padded(&basis);
        assert_reproduces(&rows, &w, &basis, 1e-9);
        assert_inverse(&basis, 1e-9);
    }
}

#[test]
fn a_body_that_does_not_move_drops_out() {
    let mut rng = Lcg(23);
    for (count, span) in [(12, 6), (3, 3)] {
        let rows = rows_in_span(&mut rng, count, span);
        let (jtj, gtj) = sums(&rows, &ZERO);
        assert!(
            matches!(find(&jtj, &gtj), Ok(None)),
            "{count} rows in {span}"
        );
    }
    assert!(matches!(find(&ZERO, &ZERO), Ok(None)), "no J at all");
}

#[test]
fn locked_directions_restrict_w_to_its_range() {
    let mut rng = Lcg(24);
    for values in [
        [1.3, 0.8, 0.5, 0.0, 0.0, 0.0],
        [2.0, 1.0, 0.6, 0.4, 0.2, 0.0],
    ] {
        let w = with_eigenvalues(&mut rng, values);
        let rank = values.iter().filter(|&&v| v > 0.0).count();
        for (count, span) in [(12, 6), (6, 4)] {
            let rows = rows_in_span(&mut rng, count, span);
            let (jtj, gtj) = sums(&rows, &w);
            let basis = moving(find(&jtj, &gtj));
            assert!(
                directions(&basis) <= rank.min(span),
                "rank {rank}, span {span}"
            );
            assert_padded(&basis);
            assert_reproduces(&rows, &w, &basis, 1e-9);
            assert_inverse(&basis, 1e-9);
        }
    }
}

#[test]
fn a_negative_eigenvalue_at_rounding_size_is_dropped() {
    let mut rng = Lcg(25);
    let w = with_eigenvalues(&mut rng, [1.0, 0.5, 0.3, 0.2, 0.1, -1e-9]);
    let rows = rows_in_span(&mut rng, 12, 6);
    let (jtj, gtj) = sums(&rows, &w);
    let basis = moving(find(&jtj, &gtj));
    assert_eq!(directions(&basis), 5);
    assert_reproduces(&rows, &w, &basis, 1e-8);
    assert_inverse(&basis, 1e-9);
}

#[test]
fn a_negative_eigenvalue_is_dropped_down_to_the_floor_and_refused_past_it() {
    // Literal shares of the largest eigenvalue, 1.0, not multiples of the constant: the floor's value is what the
    // test holds, so a floor moved to 1e-5 would let the second case through.
    for (smallest, refused) in [(-5e-7, false), (-2e-6, true)] {
        let mut rng = Lcg(27);
        let w = with_eigenvalues(&mut rng, [1.0, 0.5, 0.3, 0.2, 0.1, smallest]);
        let rows = rows_in_span(&mut rng, 12, 6);
        let (jtj, gtj) = sums(&rows, &w);
        let found = find(&jtj, &gtj);
        if refused {
            assert_eq!(
                found.err(),
                Some(BasisError::NotSemiDefinite),
                "{smallest:e}"
            );
        } else {
            assert_eq!(directions(&moving(found)), 5, "{smallest:e}");
        }
    }
}

#[test]
fn a_negative_direction_is_refused() {
    let mut rng = Lcg(26);
    let w = with_eigenvalues(&mut rng, [1.0, 0.5, 0.3, 0.2, 0.1, -0.05]);
    for (count, span) in [(12, 6), (6, 4)] {
        let rows = rows_in_span(&mut rng, count, span);
        let (jtj, gtj) = sums(&rows, &w);
        // With fewer directions than six the negative one may fall outside the rows' span: then the body moves,
        // and only a W~ that keeps it is refused.
        match (span, find(&jtj, &gtj)) {
            (6, found) => assert_eq!(found.err(), Some(BasisError::NotSemiDefinite)),
            (_, Ok(Some(basis))) => {
                assert_reproduces(&rows, &w, &basis, 1e-9);
                assert_inverse(&basis, 1e-9);
            }
            (_, found) => assert_eq!(
                found.err(),
                Some(BasisError::NotSemiDefinite),
                "span {span}"
            ),
        }
    }
}

/// J^T J and G^T J of one body from a sub-problem cut out of a captured game call, as f64 bits. Its rows span five
/// directions exactly: J^T J's smallest eigenvalue is -7e-21 of its largest. With an identity-path floor of 1e-10 the
/// Cholesky of J^T J keeps a last pivot of rounding, W comes out with a direction at -0.98 of its largest, and the
/// body is refused as not semi-definite.
const FIVE_DIRECTIONS_JTJ: [u64; 36] = [
    0x3ff0000005db2012,
    0xbe47405216000000,
    0xbe48d27ffb980000,
    0xbd6478e3e666a000,
    0xbe57e26ff7301960,
    0xbf09bf0cd1743e70,
    0xbe47405216000000,
    0x3ff000002c6a0419,
    0xbe767684fabac000,
    0x3e57f137e09fa21a,
    0x3e01681145de5d00,
    0x3f7454329a56fa1a,
    0xbe48d27ffb980000,
    0xbe767684fabac000,
    0x3ff00000278d34c5,
    0x3f09bf0b43913260,
    0xbf74543287650d70,
    0xbdfe6f3da2d86400,
    0xbd6478e3e666a000,
    0x3e57f137e09fa21a,
    0x3f09bf0b43913260,
    0x3f19a977120d161e,
    0xbf8443272e8fb0fc,
    0x3ed2cbdcbb74c400,
    0xbe57e26ff7301960,
    0x3e01681145de5d00,
    0xbf74543287650d70,
    0xbf8443272e8fb0fc,
    0x3fefff66b6f77846,
    0xbe650ecc91000000,
    0xbf09bf0cd1743e70,
    0x3f7454329a56fa1a,
    0xbdfe6f3da2d86400,
    0x3ed2cbdcbb74c400,
    0xbe650ecc91000000,
    0x3ff00019fc6ad768,
];
const FIVE_DIRECTIONS_GTJ: [u64; 36] = [
    0x3fd5d867d70317cd,
    0xbe2dc13868000000,
    0xbe31332cc1f00000,
    0xbd4c5c3e2fbc8000,
    0xbe404df602c4a1c0,
    0xbef1937d713e07d0,
    0xbe2f10ad50000000,
    0x3fd5d867fc8cea21,
    0xbe5c98f595fdf000,
    0x3e405843daa66ea9,
    0x3de6730e322ad240,
    0x3f5bc176e7907153,
    0xbe30e813827a4000,
    0xbe5fa88b73fac400,
    0x3fd5d867e8086ab4,
    0x3ef1937c5e88c160,
    0xbf5bc176bc10c5f0,
    0xbde567ab24dd7360,
    0xbd9b4b8476bb232d,
    0x3e901589fde16ce7,
    0x3f414be0cc9768d0,
    0x3f513d61916fb4ce,
    0xbfbb397b4f1cc26f,
    0x3f09410f0f37b000,
    0xbe900b85a55ea48e,
    0x3e33114062632c44,
    0xbfab506229b63b40,
    0xbfbb397b7e786f34,
    0x40257f007f700c6e,
    0xbe7edd7070000000,
    0xbf414be20cc69082,
    0x3fab50627366094d,
    0xbe36be093ca90974,
    0x3f0941d4a9b66400,
    0xbead0f1ddd800000,
    0x40257f8a837f043c,
];

fn from_bits(bits: &[u64; 36]) -> Mat6 {
    std::array::from_fn(|i| std::array::from_fn(|j| f64::from_bits(bits[6 * i + j])))
}

#[test]
fn a_body_whose_rows_span_five_directions_exactly_gets_a_basis_of_five() {
    let jtj = from_bits(&FIVE_DIRECTIONS_JTJ);
    let gtj = from_bits(&FIVE_DIRECTIONS_GTJ);
    let basis = moving(find(&jtj, &gtj));
    assert_eq!(directions(&basis), 5);
    assert_padded(&basis);
    assert_inverse(&basis, 1e-9);
}

#[test]
fn a_value_that_is_not_finite_is_refused() {
    let mut rng = Lcg(27);
    let rows = rows_in_span(&mut rng, 12, 6);
    let (mut jtj, mut gtj) = sums(&rows, &IDENTITY);
    jtj[2][3] = f64::NAN;
    assert_eq!(find(&jtj, &gtj).err(), Some(BasisError::NonFinite));
    jtj[2][3] = 0.0;
    gtj[5][0] = f64::INFINITY;
    assert_eq!(find(&jtj, &gtj).err(), Some(BasisError::NonFinite));
}
