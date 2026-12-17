//! Each kernel against a scalar model of its operation order, bit for bit: `mul_add` stands for one FMA lane,
//! and the reductions add in the order the shuffles do.

use super::*;
use crate::test_support::{Lcg, cpu};

fn values(rng: &mut Lcg, len: usize) -> Vec<f64> {
    (0..len).map(|_| f64::from(rng.value())).collect()
}

/// `hsum`: the low and high halves added lane by lane, then the two lanes.
fn hsum_model(v: [f64; 4]) -> f64 {
    (v[0] + v[2]) + (v[1] + v[3])
}

/// One lane of `reduce4`: horizontal pairs, then the pairs' sums.
fn reduce_model(v: [f64; 4]) -> f64 {
    (v[0] + v[1]) + (v[2] + v[3])
}

fn dot_model<T: Copy + Into<f64>>(a: &[T], b: &[f64]) -> f64 {
    let len = a.len().min(b.len());
    let lane = |at: usize, acc: f64| a[at].into().mul_add(b[at], acc);
    let mut s = [[0.0f64; 4]; 4];
    let mut k = 0;
    while k + 16 <= len {
        for (c, acc) in s.iter_mut().enumerate() {
            for (l, value) in acc.iter_mut().enumerate() {
                *value = lane(k + 4 * c + l, *value);
            }
        }
        k += 16;
    }
    while k + 4 <= len {
        for (l, value) in s[0].iter_mut().enumerate() {
            *value = lane(k + l, *value);
        }
        k += 4;
    }
    let lanes = std::array::from_fn(|l| (s[0][l] + s[1][l]) + (s[2][l] + s[3][l]));
    let mut sum = hsum_model(lanes);
    for i in k..len {
        sum += a[i].into() * b[i];
    }
    sum
}

/// The four lanes of row `a` dotted with rows `b` over `chunks`.
fn chunk_lanes(l: &[f64], stride: usize, a: usize, b: [usize; 4], chunks: &[u32]) -> [[f64; 4]; 4] {
    let mut s = [[0.0f64; 4]; 4];
    for &chunk in chunks {
        let k = chunk as usize;
        for (c, acc) in s.iter_mut().enumerate() {
            for (lane, value) in acc.iter_mut().enumerate() {
                *value = l[a * stride + k + lane].mul_add(l[b[c] * stride + k + lane], *value);
            }
        }
    }
    s
}

fn finish_tile_model(
    l: &mut [f64],
    stride: usize,
    rows: Range<usize>,
    j0: usize,
    chunks: &[u32],
    inverse: &BlockInverse,
) {
    for row in rows {
        let s = chunk_lanes(l, stride, row, [j0, j0 + 1, j0 + 2, j0 + 3], chunks);
        let t: [f64; 4] = std::array::from_fn(|c| l[row * stride + j0 + c] - reduce_model(s[c]));
        for lane in 0..4 {
            let mut value = t[0] * inverse[0][lane];
            for (k, column) in inverse.iter().enumerate().skip(1) {
                value = t[k].mul_add(column[lane], value);
            }
            l[row * stride + j0 + lane] = value;
        }
    }
}

fn bits(values: &[f64]) -> Vec<u64> {
    values.iter().map(|v| v.to_bits()).collect()
}

#[test]
fn dot_adds_in_the_models_order() {
    let mut rng = Lcg(11);
    for len in (0..=40).chain([63, 64, 65, 200]) {
        let (a, b) = (values(&mut rng, len), values(&mut rng, len + 3));
        let ours = dot(cpu(), &a, &b);
        assert_eq!(ours.to_bits(), dot_model(&a, &b).to_bits(), "len {len}");
    }
}

#[test]
fn dot_mixed_adds_in_the_models_order() {
    let mut rng = Lcg(12);
    for len in (0..=40).chain([63, 64, 65, 200]) {
        let a: Vec<f32> = (0..len).map(|_| rng.value()).collect();
        let x = values(&mut rng, len);
        let ours = dot_mixed(cpu(), &a, &x);
        assert_eq!(ours.to_bits(), dot_model(&a, &x).to_bits(), "len {len}");
    }
}

/// A 24 x 24 L of random values, a block inverse of random values, and the tile at columns 12..16.
fn tile_case(seed: u64) -> (Vec<f64>, BlockInverse) {
    let mut rng = Lcg(seed);
    let l = values(&mut rng, 24 * 24);
    let inverse = [0; 4].map(|_| [0; 4].map(|_| f64::from(rng.value())));
    (l, inverse)
}

fn chunk_list(offsets: &[usize]) -> Chunks {
    let mut chunks = Chunks::try_with_capacity(offsets.len()).unwrap();
    for &k in offsets {
        chunks.push(k);
    }
    chunks
}

#[test]
fn finish_tile_matches_the_model_for_odd_and_even_row_counts() {
    const STRIDE: usize = 24;
    for (seed, rows) in [(21, 16..21), (22, 16..22), (23, 17..18), (24, 20..24)] {
        for offsets in [&[0, 4, 8][..], &[0, 8], &[], &[4]] {
            let chunks = chunk_list(offsets);
            let (mut ours, inverse) = tile_case(seed);
            let mut model = ours.clone();
            finish_tile(
                cpu(),
                &mut ours,
                STRIDE,
                rows.clone(),
                12,
                &chunks,
                &inverse,
            );
            finish_tile_model(&mut model, STRIDE, rows.clone(), 12, &chunks.0, &inverse);
            assert_eq!(
                bits(&ours),
                bits(&model),
                "rows {rows:?}, chunks {offsets:?}"
            );
        }
    }
}

#[test]
fn a_chunk_of_zeros_in_the_columns_rows_changes_nothing() {
    const STRIDE: usize = 24;
    let (mut with_zero_chunk, inverse) = tile_case(31);
    for row in 12..16 {
        with_zero_chunk[row * STRIDE + 4..row * STRIDE + 8].fill(0.0);
    }
    let mut skipped = with_zero_chunk.clone();
    let (all, skip) = (chunk_list(&[0, 4, 8]), chunk_list(&[0, 8]));
    finish_tile(
        cpu(),
        &mut with_zero_chunk,
        STRIDE,
        16..23,
        12,
        &all,
        &inverse,
    );
    finish_tile(cpu(), &mut skipped, STRIDE, 16..23, 12, &skip, &inverse);
    assert_eq!(bits(&with_zero_chunk), bits(&skipped));

    let (l, _) = tile_case(32);
    let mut l = l;
    for row in 8..12 {
        l[row * STRIDE..row * STRIDE + 4].fill(0.0);
    }
    let (all, skip) = (
        dot2x4(
            cpu(),
            &l,
            STRIDE,
            [14, 15],
            [8, 9, 10, 11],
            &chunk_list(&[0, 4]),
        ),
        dot2x4(
            cpu(),
            &l,
            STRIDE,
            [14, 15],
            [8, 9, 10, 11],
            &chunk_list(&[4]),
        ),
    );
    for r in 0..2 {
        assert_eq!(bits(&all[r]), bits(&skip[r]));
    }
}

#[test]
fn dot2x4_matches_the_model() {
    const STRIDE: usize = 24;
    let (l, _) = tile_case(41);
    for (a_rows, b_rows) in [([20, 21], [16, 17, 18, 19]), ([18, 18], [16, 17, 17, 17])] {
        for offsets in [&[0, 4, 8, 12][..], &[4, 12], &[]] {
            let chunks = chunk_list(offsets);
            let ours = dot2x4(cpu(), &l, STRIDE, a_rows, b_rows, &chunks);
            for (r, &a) in a_rows.iter().enumerate() {
                let lanes = chunk_lanes(&l, STRIDE, a, b_rows, &chunks.0);
                let model = lanes.map(hsum_model);
                assert_eq!(bits(&ours[r]), bits(&model), "{a_rows:?} x {b_rows:?}");
            }
        }
    }
}

#[test]
#[should_panic(expected = "every chunk ends at or before the tile's first column")]
fn finish_tile_refuses_a_chunk_past_the_tile() {
    let (mut l, inverse) = tile_case(51);
    finish_tile(
        cpu(),
        &mut l,
        24,
        16..20,
        12,
        &chunk_list(&[0, 12]),
        &inverse,
    );
}

#[test]
#[should_panic(expected = "the tile's rows come after its four columns' rows")]
fn finish_tile_refuses_rows_that_overlap_the_tile() {
    let (mut l, inverse) = tile_case(52);
    finish_tile(cpu(), &mut l, 24, 14..20, 12, &chunk_list(&[0]), &inverse);
}

#[test]
#[should_panic(expected = "every row read or written lies inside L")]
fn finish_tile_refuses_a_row_past_l() {
    let (mut l, inverse) = tile_case(53);
    finish_tile(cpu(), &mut l, 24, 16..25, 12, &chunk_list(&[0]), &inverse);
}

#[test]
#[should_panic(expected = "every row read lies inside L")]
fn dot2x4_refuses_a_row_past_l() {
    let (l, _) = tile_case(54);
    let _ = dot2x4(cpu(), &l, 24, [24, 0], [0, 1, 2, 3], &chunk_list(&[0]));
}

// Offsets near usize::MAX must not wrap past the checks: release builds do not trap overflow.
#[test]
#[should_panic(expected = "the tile's rows come after its four columns' rows")]
fn finish_tile_refuses_a_tile_whose_end_overflows() {
    let inverse = [[0.0; 4]; 4];
    finish_tile(
        cpu(),
        &mut [0.0; 4],
        4,
        0..1,
        usize::MAX - 3,
        &chunk_list(&[]),
        &inverse,
    );
}

#[test]
#[should_panic(expected = "every row read lies inside L")]
fn dot2x4_refuses_a_row_whose_end_overflows() {
    let _ = dot2x4(
        cpu(),
        &[0.0; 4],
        4,
        [usize::MAX, 0],
        [0; 4],
        &chunk_list(&[]),
    );
}

#[test]
#[should_panic(expected = "every chunk lies inside a row")]
fn dot2x4_refuses_a_chunk_past_a_row() {
    let (l, _) = tile_case(55);
    let _ = dot2x4(cpu(), &l, 24, [8, 9], [0, 1, 2, 3], &chunk_list(&[0, 21]));
}

// The kernels check only the last chunk, so a list out of order must never be built.
#[test]
#[should_panic(expected = "chunk offsets increase")]
fn a_chunk_list_refuses_an_offset_out_of_order() {
    let _ = chunk_list(&[8, 4]);
}

#[test]
#[should_panic(expected = "chunk offsets increase")]
fn a_chunk_list_refuses_a_repeated_offset() {
    let _ = chunk_list(&[4, 4]);
}
