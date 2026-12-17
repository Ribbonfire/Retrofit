//! The solver's AVX2/FMA kernels, and all of the crate's pointer arithmetic: the other `unsafe` blocks only call AVX
//! code under an [`Avx2Fma`] proof. Each public function takes an [`Avx2Fma`] proof and checks the bounds its pointer
//! arithmetic relies on before it enters the `#[target_feature]` body.
//!
//! The kernels fix the order of every floating-point operation. The bits of the factor and of the answers depend
//! on it, and the gates compare both with the reference solver bit for bit, so an "equivalent" rewrite (another
//! accumulator count, another reduction order) is a different solver.

use std::arch::x86_64::{
    __m256d, _mm_add_pd, _mm_add_sd, _mm_cvtsd_f64, _mm_loadu_ps, _mm_unpackhi_pd, _mm256_add_pd,
    _mm256_blend_pd, _mm256_castpd256_pd128, _mm256_cvtps_pd, _mm256_extractf128_pd,
    _mm256_fmadd_pd, _mm256_hadd_pd, _mm256_loadu_pd, _mm256_mul_pd, _mm256_permute2f128_pd,
    _mm256_permute4x64_pd, _mm256_setzero_pd, _mm256_storeu_pd, _mm256_sub_pd,
};
use std::collections::TryReserveError;
use std::ops::Range;

use crate::cpu::Avx2Fma;

/// The inverse of a 4 x 4 lower-triangular block of L, by columns.
pub type BlockInverse = [[f64; 4]; 4];

/// The offsets of a list of 4-column chunks of L, strictly increasing, so the last one bounds them all: a
/// kernel checks a whole list in O(1) instead of a pass over it on every call.
#[derive(Clone, Debug)]
pub struct Chunks(Vec<u32>);

impl Chunks {
    pub fn try_with_capacity(capacity: usize) -> Result<Self, TryReserveError> {
        let mut offsets = Vec::new();
        offsets.try_reserve_exact(capacity)?;
        Ok(Self(offsets))
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// # Panics
    /// If `k` is not above the last offset pushed, or past `u32::MAX`.
    pub fn push(&mut self, k: usize) {
        let k =
            u32::try_from(k).expect("a chunk offset lies inside L, whose rows are counted in u32");
        assert!(
            self.0.last().is_none_or(|&last| last < k),
            "chunk offsets increase"
        );
        self.0.push(k);
    }

    // One past the last column the chunks cover; 0 for no chunks.
    fn end(&self) -> usize {
        self.0.last().map_or(0, |&k| k as usize + 4)
    }
}

/// `a . b` over the shorter of the two: four 4-lane FMA accumulators over 16-value steps, then 4-value steps
/// into the first, then the tail added one product at a time.
#[inline]
pub fn dot(_cpu: Avx2Fma, a: &[f64], b: &[f64]) -> f64 {
    // SAFETY: the proof says this CPU has AVX2 and FMA; `dot_avx` reads only inside both slices.
    unsafe { dot_avx(a, b) }
}

/// A float32 row of A dotted with a float64 vector in float64, accumulated as [`dot`] does.
#[inline]
pub fn dot_mixed(_cpu: Avx2Fma, a: &[f32], x: &[f64]) -> f64 {
    // SAFETY: as for `dot`.
    unsafe { dot_mixed_avx(a, x) }
}

/// One 4-column tile of the factor's row-wise (Crout) sweep. `l` is row-major with `stride` values per row.
/// For each row r in `rows`, whose columns `j0..j0 + 4` all lie left of the diagonal:
/// `s_c = l[r][j0 + c] - (l[r][..j0] . l[j0 + c][..j0])`, then `l[r][j0..j0 + 4] = D^-1 s`, where `inverse[k]`
/// is the k-th column of D^-1 and D the tile's diagonal 4 x 4 block of L. The dot runs over the 4-column chunks
/// in `chunks` (offsets k, in order): a chunk left out must have every value of the four `j0 + c` rows zero
/// there, so its products would be exact zeros and adding them would change nothing (the accumulators start
/// at +0.0 and never become -0.0).
///
/// # Panics
/// If `rows` is empty or starts before `j0 + 4`, if `j0 + 4` passes `stride`, if a row runs past `l`, or if a
/// chunk ends past `j0`.
#[inline]
pub fn finish_tile(
    _cpu: Avx2Fma,
    l: &mut [f64],
    stride: usize,
    rows: Range<usize>,
    j0: usize,
    chunks: &Chunks,
    inverse: &BlockInverse,
) {
    let tile_end = j0.checked_add(4);
    assert!(
        !rows.is_empty() && tile_end.is_some_and(|end| rows.start >= end),
        "the tile's rows come after its four columns' rows"
    );
    assert!(
        tile_end.is_some_and(|end| end <= stride) && rows.end.saturating_mul(stride) <= l.len(),
        "every row read or written lies inside L"
    );
    assert!(
        chunks.end() <= j0,
        "every chunk ends at or before the tile's first column"
    );
    // SAFETY: AVX2 and FMA by the proof. Rows j0..j0 + 4 and `rows` lie inside `l` (checked above) and are
    // disjoint, because every row of `rows` comes after j0 + 3; the reads stop at column j0 + 4 <= stride.
    unsafe { finish_tile_avx(l.as_mut_ptr(), stride, rows, j0, &chunks.0, inverse) }
}

/// `out[r][c]` = the dot of rows `a_rows[r]` and `b_rows[c]` of `l` (row-major, `stride` per row) over the
/// 4-column chunks in `chunks` (offsets k, in order); as in [`finish_tile`], a chunk left out must hold zeros in
/// every b row.
///
/// # Panics
/// If a row lies past `l` or a chunk past `stride`.
#[inline]
pub fn dot2x4(
    _cpu: Avx2Fma,
    l: &[f64],
    stride: usize,
    a_rows: [usize; 2],
    b_rows: [usize; 4],
    chunks: &Chunks,
) -> [[f64; 4]; 2] {
    let last_row = a_rows.into_iter().chain(b_rows).max().unwrap_or(0);
    assert!(
        last_row
            .checked_add(1)
            .and_then(|rows| rows.checked_mul(stride))
            .is_some_and(|end| end <= l.len()),
        "every row read lies inside L"
    );
    assert!(chunks.end() <= stride, "every chunk lies inside a row");
    let base = l.as_ptr();
    // SAFETY: each row index is inside `l` (checked above), so the pointers start rows of `l`.
    let a = a_rows.map(|r| unsafe { base.add(r * stride) });
    // SAFETY: as above.
    let b = b_rows.map(|r| unsafe { base.add(r * stride) });
    // SAFETY: AVX2 and FMA by the proof; every chunk's four values lie inside each row (checked above).
    unsafe { dot2x4_avx(a, b, &chunks.0) }
}

/// [sum(v0), sum(v1), sum(v2), sum(v3)].
#[target_feature(enable = "avx2,fma")]
fn reduce4(v0: __m256d, v1: __m256d, v2: __m256d, v3: __m256d) -> __m256d {
    let h01 = _mm256_hadd_pd(v0, v1);
    let h23 = _mm256_hadd_pd(v2, v3);
    let swapped = _mm256_permute2f128_pd::<0x21>(h01, h23);
    let blended = _mm256_blend_pd::<0b1100>(h01, h23);
    _mm256_add_pd(swapped, blended)
}

/// The sum over k of s[k] times column k.
#[target_feature(enable = "avx2,fma")]
fn apply_inverse(s: __m256d, columns: &[__m256d; 4]) -> __m256d {
    let mut l = _mm256_mul_pd(_mm256_permute4x64_pd::<0x00>(s), columns[0]);
    l = _mm256_fmadd_pd(_mm256_permute4x64_pd::<0x55>(s), columns[1], l);
    l = _mm256_fmadd_pd(_mm256_permute4x64_pd::<0xAA>(s), columns[2], l);
    _mm256_fmadd_pd(_mm256_permute4x64_pd::<0xFF>(s), columns[3], l)
}

#[target_feature(enable = "avx2,fma")]
fn hsum(v: __m256d) -> f64 {
    let low = _mm256_castpd256_pd128(v);
    let high = _mm256_extractf128_pd::<1>(v);
    let pair = _mm_add_pd(low, high);
    _mm_cvtsd_f64(_mm_add_sd(pair, _mm_unpackhi_pd(pair, pair)))
}

/// # Safety
/// `l` must point to a buffer where rows `j0..j0 + 4` and every row of `rows` (each `stride` values from
/// `row * stride`) are valid, the written rows disjoint from the read ones, with j0 + 4 <= stride and every
/// chunk offset k + 4 <= j0.
#[target_feature(enable = "avx2,fma")]
unsafe fn finish_tile_avx(
    l: *mut f64,
    stride: usize,
    rows: Range<usize>,
    j0: usize,
    chunks: &[u32],
    inverse: &BlockInverse,
) {
    // SAFETY: each inverse column is four contiguous f64.
    let columns = inverse.map(|c| unsafe { _mm256_loadu_pd(c.as_ptr()) });
    // SAFETY: rows j0..j0 + 4 are valid (caller contract).
    let b = [0, 1, 2, 3].map(|c| unsafe { l.add((j0 + c) * stride).cast_const() });
    let last = rows.end - 1;
    let mut pair = rows.start;
    while pair <= last {
        // SAFETY: both rows are in `rows` (caller contract).
        let (a0, a1) = unsafe { (l.add(pair * stride), l.add((pair + 1).min(last) * stride)) };
        let z = _mm256_setzero_pd();
        let (mut s00, mut s01, mut s02, mut s03) = (z, z, z, z);
        let (mut s10, mut s11, mut s12, mut s13) = (z, z, z, z);
        for &chunk in chunks {
            let k = chunk as usize;
            // SAFETY: k + 4 <= j0 <= stride (caller contract), so every load stays inside its row.
            unsafe {
                let b0 = _mm256_loadu_pd(b[0].add(k));
                let b1 = _mm256_loadu_pd(b[1].add(k));
                let b2 = _mm256_loadu_pd(b[2].add(k));
                let b3 = _mm256_loadu_pd(b[3].add(k));
                let x0 = _mm256_loadu_pd(a0.add(k));
                s00 = _mm256_fmadd_pd(x0, b0, s00);
                s01 = _mm256_fmadd_pd(x0, b1, s01);
                s02 = _mm256_fmadd_pd(x0, b2, s02);
                s03 = _mm256_fmadd_pd(x0, b3, s03);
                let x1 = _mm256_loadu_pd(a1.add(k));
                s10 = _mm256_fmadd_pd(x1, b0, s10);
                s11 = _mm256_fmadd_pd(x1, b1, s11);
                s12 = _mm256_fmadd_pd(x1, b2, s12);
                s13 = _mm256_fmadd_pd(x1, b3, s13);
            }
        }
        // Both rows are read before either is written: with an odd row count a0 == a1.
        // SAFETY: columns j0..j0 + 4 of both rows are inside the rows (j0 + 4 <= stride).
        unsafe {
            let t0 = _mm256_sub_pd(_mm256_loadu_pd(a0.add(j0)), reduce4(s00, s01, s02, s03));
            let t1 = _mm256_sub_pd(_mm256_loadu_pd(a1.add(j0)), reduce4(s10, s11, s12, s13));
            _mm256_storeu_pd(a0.add(j0), apply_inverse(t0, &columns));
            _mm256_storeu_pd(a1.add(j0), apply_inverse(t1, &columns));
        }
        pair += 2;
    }
}

/// # Safety
/// Every pointer must be valid for reads of k + 4 values for every chunk offset k.
#[target_feature(enable = "avx2,fma")]
unsafe fn dot2x4_avx(a: [*const f64; 2], b: [*const f64; 4], chunks: &[u32]) -> [[f64; 4]; 2] {
    let z = _mm256_setzero_pd();
    let (mut s00, mut s01, mut s02, mut s03) = (z, z, z, z);
    let (mut s10, mut s11, mut s12, mut s13) = (z, z, z, z);
    for &chunk in chunks {
        let k = chunk as usize;
        // SAFETY: k + 4 values are readable behind each pointer (caller contract).
        unsafe {
            let b0 = _mm256_loadu_pd(b[0].add(k));
            let b1 = _mm256_loadu_pd(b[1].add(k));
            let b2 = _mm256_loadu_pd(b[2].add(k));
            let b3 = _mm256_loadu_pd(b[3].add(k));
            let a0 = _mm256_loadu_pd(a[0].add(k));
            s00 = _mm256_fmadd_pd(a0, b0, s00);
            s01 = _mm256_fmadd_pd(a0, b1, s01);
            s02 = _mm256_fmadd_pd(a0, b2, s02);
            s03 = _mm256_fmadd_pd(a0, b3, s03);
            let a1 = _mm256_loadu_pd(a[1].add(k));
            s10 = _mm256_fmadd_pd(a1, b0, s10);
            s11 = _mm256_fmadd_pd(a1, b1, s11);
            s12 = _mm256_fmadd_pd(a1, b2, s12);
            s13 = _mm256_fmadd_pd(a1, b3, s13);
        }
    }
    [
        [hsum(s00), hsum(s01), hsum(s02), hsum(s03)],
        [hsum(s10), hsum(s11), hsum(s12), hsum(s13)],
    ]
}

#[target_feature(enable = "avx2,fma")]
fn dot_avx(a: &[f64], b: &[f64]) -> f64 {
    let len = a.len().min(b.len());
    let (pa, pb) = (a.as_ptr(), b.as_ptr());
    // Four accumulators: FMA latency is 4 cycles, so fewer chains leave the FMA ports idle.
    let mut s = [_mm256_setzero_pd(); 4];
    let mut k = 0;
    while k + 16 <= len {
        for (c, acc) in s.iter_mut().enumerate() {
            let at = k + 4 * c;
            // SAFETY: k + 16 <= len, so lanes at..at + 4 lie inside both slices.
            *acc = unsafe {
                _mm256_fmadd_pd(
                    _mm256_loadu_pd(pa.add(at)),
                    _mm256_loadu_pd(pb.add(at)),
                    *acc,
                )
            };
        }
        k += 16;
    }
    while k + 4 <= len {
        // SAFETY: k + 4 <= len.
        s[0] = unsafe {
            _mm256_fmadd_pd(_mm256_loadu_pd(pa.add(k)), _mm256_loadu_pd(pb.add(k)), s[0])
        };
        k += 4;
    }
    let mut sum = hsum(_mm256_add_pd(
        _mm256_add_pd(s[0], s[1]),
        _mm256_add_pd(s[2], s[3]),
    ));
    for i in k..len {
        sum += a[i] * b[i];
    }
    sum
}

#[target_feature(enable = "avx2,fma")]
fn dot_mixed_avx(a: &[f32], x: &[f64]) -> f64 {
    let len = a.len().min(x.len());
    let (pa, px) = (a.as_ptr(), x.as_ptr());
    let mut s = [_mm256_setzero_pd(); 4];
    let mut k = 0;
    while k + 16 <= len {
        for (c, acc) in s.iter_mut().enumerate() {
            let at = k + 4 * c;
            // SAFETY: k + 16 <= len, so lanes at..at + 4 lie inside both slices.
            *acc = unsafe {
                _mm256_fmadd_pd(
                    _mm256_cvtps_pd(_mm_loadu_ps(pa.add(at))),
                    _mm256_loadu_pd(px.add(at)),
                    *acc,
                )
            };
        }
        k += 16;
    }
    while k + 4 <= len {
        // SAFETY: k + 4 <= len.
        s[0] = unsafe {
            _mm256_fmadd_pd(
                _mm256_cvtps_pd(_mm_loadu_ps(pa.add(k))),
                _mm256_loadu_pd(px.add(k)),
                s[0],
            )
        };
        k += 4;
    }
    let mut sum = hsum(_mm256_add_pd(
        _mm256_add_pd(s[0], s[1]),
        _mm256_add_pd(s[2], s[3]),
    ));
    for i in k..len {
        sum += f64::from(a[i]) * x[i];
    }
    sum
}

#[cfg(test)]
mod tests;
