//! Deterministic inputs and CPU-state probes shared by the crate's unit tests.

use crate::cpu::Avx2Fma;
use crate::jform::{Block, JForm, JROW};
use crate::problem::Problem;

/// A small linear congruential generator, so every run sees the same inputs.
pub(crate) struct Lcg(pub(crate) u64);

impl Lcg {
    pub(crate) fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 32) as u32
    }

    pub(crate) fn below(&mut self, k: u32) -> u32 {
        self.next() % k
    }

    /// Uniform in 0..=1.
    pub(crate) fn unit(&mut self) -> f32 {
        self.next() as f32 / u32::MAX as f32
    }

    /// Mostly ordinary values in -2..2, with exact zeros of both signs mixed in.
    pub(crate) fn value(&mut self) -> f32 {
        match self.below(10) {
            0 => 0.0,
            1 => -0.0,
            _ => (self.unit() - 0.5) * 4.0,
        }
    }
}

/// A body's inverse mass and symmetric inverse world inertia, as the game multiplies J by them.
#[derive(Clone, Copy)]
pub(crate) struct InverseMass {
    pub(crate) linear: f32,
    pub(crate) angular: [[f32; 3]; 3],
}

impl InverseMass {
    /// A body that does not move: the game's rows for it hold J and a zero JinvM.
    pub(crate) const STATIC: Self = Self {
        linear: 0.0,
        angular: [[0.0; 3]; 3],
    };

    pub(crate) fn random(rng: &mut Lcg) -> Self {
        let mut unit = || rng.next() as f32 / u32::MAX as f32;
        let (d0, d1, d2, s01, s02, s12) = (unit(), unit(), unit(), unit(), unit(), unit());
        Self {
            linear: 0.1 + 2.0 * unit(),
            angular: [
                [1.0 + d0, 0.2 * s01, 0.2 * s02],
                [0.2 * s01, 1.0 + d1, 0.2 * s12],
                [0.2 * s02, 0.2 * s12, 1.0 + d2],
            ],
        }
    }

    /// JinvM's row for J's `row`: the linear lanes times the inverse mass, the angular lanes times the
    /// inverse inertia.
    pub(crate) fn times(&self, row: &[f32]) -> [f32; JROW] {
        let mut out = [f32::NAN; JROW];
        for lane in 0..3 {
            out[lane] = row[lane] * self.linear;
            out[4 + lane] = (0..3).map(|k| self.angular[lane][k] * row[4 + k]).sum();
        }
        out
    }
}

/// A random J-form as the game writes one.
pub(crate) struct RandomJForm {
    pub(crate) n: usize,
    pub(crate) j: Vec<f32>,
    pub(crate) jinvm: Vec<f32>,
    pub(crate) blocks: Vec<Block>,
    pub(crate) bodies: usize,
}

impl RandomJForm {
    /// Constraints of 1-6 rows between two different bodies, some with no body on one side (its rows are
    /// zero, as the game writes them), and JinvM = J M^-1 per body, so A is the symmetric matrix the game
    /// forms. The padding lanes hold NaN, so reading them anywhere shows up in every result.
    pub(crate) fn new(seed: u64, constraints: usize, bodies: u32) -> Self {
        let mut rng = Lcg(seed);
        let masses: Vec<InverseMass> = (0..bodies).map(|_| InverseMass::random(&mut rng)).collect();
        let mut blocks = Vec::with_capacity(constraints);
        let mut row = 0;
        for _ in 0..constraints {
            let rows = [1, 1, 1, 2, 3, 3, 6][rng.below(7) as usize];
            let first = rng.below(bodies);
            let second = (first + 1 + rng.below(bodies - 1)) % bodies;
            let (body_a, body_b) = match rng.below(10) {
                0 => (-1, second as i32),
                1 => (first as i32, -1),
                _ => (first as i32, second as i32),
            };
            blocks.push(Block {
                row,
                rows,
                body_a,
                body_b,
            });
            row += rows;
        }
        let n = row as usize;
        let mut j = vec![f32::NAN; 2 * n * JROW];
        let mut jinvm = vec![f32::NAN; 2 * n * JROW];
        for block in &blocks {
            for (side, body) in [block.body_a, block.body_b].into_iter().enumerate() {
                for r in 0..block.rows as usize {
                    let at = (2 * block.row as usize + side * block.rows as usize + r) * JROW;
                    let row = &mut j[at..at + JROW];
                    for lane in [0, 1, 2, 4, 5, 6] {
                        row[lane] = if body < 0 { 0.0 } else { rng.value() };
                    }
                    let scaled = match usize::try_from(body) {
                        Ok(body) => masses[body].times(row),
                        Err(_) => [0.0, 0.0, 0.0, f32::NAN, 0.0, 0.0, 0.0, f32::NAN],
                    };
                    jinvm[at..at + JROW].copy_from_slice(&scaled);
                }
            }
        }
        Self {
            n,
            j,
            jinvm,
            blocks,
            bodies: bodies as usize,
        }
    }

    pub(crate) fn form(&self) -> JForm<'_> {
        JForm::new(self.n, &self.j, &self.jinvm, &self.blocks, self.bodies).unwrap()
    }

    /// The J-form indexes of `body`'s rows: `2 * row + side * rows + r`.
    pub(crate) fn rows_of(&self, body: usize) -> Vec<usize> {
        let mut rows = Vec::new();
        for block in &self.blocks {
            for (side, on) in [block.body_a, block.body_b].into_iter().enumerate() {
                if usize::try_from(on) == Ok(body) {
                    let start = 2 * block.row as usize + side * block.rows as usize;
                    rows.extend(start..start + block.rows as usize);
                }
            }
        }
        rows
    }

    /// Gives `body` another inverse mass: its JinvM rows are J's rows times it.
    pub(crate) fn set_inverse_mass(&mut self, body: usize, mass: InverseMass) {
        for k in self.rows_of(body) {
            let at = k * JROW;
            let scaled = mass.times(&self.j[at..at + JROW]);
            self.jinvm[at..at + JROW].copy_from_slice(&scaled);
        }
    }
}

/// The vectors of a problem, owned.
pub(crate) struct Vectors {
    pub(crate) b: Vec<f32>,
    pub(crate) lo: Vec<f32>,
    pub(crate) hi: Vec<f32>,
    pub(crate) dep: Vec<i32>,
}

impl Vectors {
    /// `n` rows with b = 0, no bounds and no dependency: every row can be in the set.
    pub(crate) fn free(n: usize) -> Self {
        Self {
            b: vec![0.0; n],
            lo: vec![f32::MIN; n],
            hi: vec![f32::MAX; n],
            dep: vec![-1; n],
        }
    }

    pub(crate) fn problem(&self) -> Problem<'_> {
        Problem::new(&self.b, &self.lo, &self.hi, &self.dep)
            .expect("the vectors share one length and depend on rows that exist")
    }
}

pub(crate) fn cpu() -> Avx2Fma {
    Avx2Fma::detect().expect("the tests run on a CPU with AVX2 and FMA")
}

/// Whether this thread's upper YMM halves are in use (XINUSE bit 2, which XGETBV reads with ECX = 1).
pub(crate) fn upper_ymm_in_use() -> bool {
    assert_xinuse_readable();
    let xinuse: u32;
    // SAFETY: XGETBV with ECX = 1 is supported (asserted above); it reads XINUSE into EDX:EAX and writes nothing else.
    unsafe {
        std::arch::asm!(
            "xgetbv",
            in("ecx") 1u32,
            out("eax") xinuse,
            out("edx") _,
            options(nomem, nostack, preserves_flags)
        );
    }
    xinuse & 0b100 != 0
}

/// The same reading taken right after a 256-bit write, in one asm block so that no VZEROUPPER the compiler places
/// can come between: the probe's positive control.
pub(crate) fn upper_ymm_in_use_after_a_256_bit_write() -> bool {
    assert_xinuse_readable();
    let _ = cpu();
    // SAFETY: `cpu()` has proved AVX2, which the function's VPCMPEQD on a YMM register needs.
    unsafe { read_after_a_256_bit_write() }
}

#[target_feature(enable = "avx2")]
fn read_after_a_256_bit_write() -> bool {
    let xinuse: u32;
    // SAFETY: AVX2 is enabled here and XGETBV with ECX = 1 is supported (the caller asserted both). The asm writes
    // ymm0 and EDX:EAX, all declared, and touches no memory.
    unsafe {
        std::arch::asm!(
            "vpcmpeqd ymm0, ymm0, ymm0",
            "xgetbv",
            in("ecx") 1u32,
            out("eax") xinuse,
            out("edx") _,
            out("ymm0") _,
            options(nomem, nostack, preserves_flags)
        );
    }
    xinuse & 0b100 != 0
}

// XGETBV needs OSXSAVE (CPUID 1, ECX bit 27); ECX = 1 needs leaf 0xD to exist and its sub-leaf 1 to set EAX bit 2.
fn assert_xinuse_readable() {
    use std::arch::x86_64::{__cpuid, __cpuid_count};
    let readable = __cpuid(1).ecx & (1 << 27) != 0
        && __cpuid(0).eax >= 0xD
        && __cpuid_count(0xD, 1).eax & 0b100 != 0;
    assert!(
        readable,
        "this CPU cannot report XINUSE (XGETBV with ECX = 1), which the test needs"
    );
}

/// A sparse symmetric positive definite n x n matrix in f32, shaped like a contact problem's A: `M M^T + I / 2`
/// with three nonzeros in each row of an n x n/2 M, formed in f64 and rounded once, then mirrored.
pub(crate) fn sparse_spd(rng: &mut Lcg, n: usize) -> Vec<f32> {
    let width = (n / 2).max(1) as u32;
    let m: Vec<[(usize, f64); 3]> = (0..n)
        .map(|_| {
            [0; 3].map(|_| {
                (
                    rng.below(width) as usize,
                    f64::from((rng.unit() - 0.5) * 2.0),
                )
            })
        })
        .collect();
    let mut a = vec![0.0f32; n * n];
    for i in 0..n {
        for j in 0..=i {
            let mut sum = if i == j { 0.5 } else { 0.0 };
            for &(ci, vi) in &m[i] {
                for &(cj, vj) in &m[j] {
                    if ci == cj {
                        sum += vi * vj;
                    }
                }
            }
            a[i * n + j] = sum as f32;
            a[j * n + i] = sum as f32;
        }
    }
    a
}
