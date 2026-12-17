//! A warm solver solves without touching the heap: the game calls it from its physics threads every tick, and
//! an allocation there is a lock and a page fault away from a stall.
//!
//! This file holds one test, so nothing else allocates while it counts.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use retrofit_mlcp::{
    Avx2Fma, Block, BodySolver, Dense, GAME_CFM, JForm, JROW, JScratch, Parts, Problem, Solver,
    Split,
};

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

struct Counting;

// SAFETY: every request goes to the system allocator unchanged; counting is the only addition.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: the caller's contract for `alloc` is passed on unchanged.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from `System.alloc` with this layout, through `alloc` above.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// Rows in triples: a normal row (`0..MAX`) and two friction rows bound to it.
struct Vectors {
    b: Vec<f32>,
    lo: Vec<f32>,
    hi: Vec<f32>,
    dep: Vec<i32>,
}

impl Vectors {
    fn contacts(n: usize) -> Self {
        let b = (0..n).map(|i| ((i * 37 % 11) as f32 - 5.0) * 0.3).collect();
        let normal = |i: usize| i.is_multiple_of(3);
        Self {
            b,
            lo: (0..n).map(|i| if normal(i) { 0.0 } else { -0.6 }).collect(),
            hi: (0..n)
                .map(|i| if normal(i) { f32::MAX } else { 0.6 })
                .collect(),
            dep: (0..n)
                .map(|i| if normal(i) { -1 } else { (i - i % 3) as i32 })
                .collect(),
        }
    }

    fn problem(&self) -> Problem<'_> {
        Problem::new(&self.b, &self.lo, &self.hi, &self.dep).expect("the vectors agree")
    }
}

/// A banded, diagonally dominant (so positive definite) symmetric matrix.
fn banded(n: usize) -> Vec<f32> {
    let mut a = vec![0.0; n * n];
    for i in 0..n {
        a[i * n + i] = 4.0;
        for (offset, value) in [(1, -1.0), (7, 0.5)] {
            if i + offset < n {
                a[i * n + i + offset] = value;
                a[(i + offset) * n + i] = value;
            }
        }
    }
    a
}

/// Three-row constraints between pairs of 12 bodies, each body with its own inverse mass.
struct Jacobian {
    n: usize,
    j: Vec<f32>,
    jinvm: Vec<f32>,
    blocks: Vec<Block>,
}

const BODIES: usize = 12;

impl Jacobian {
    /// With `split`, each constraint joins two bodies of one half (0..6 or 6..12): two builds, two parts.
    fn new(constraints: usize, split: bool) -> Self {
        let n = 3 * constraints;
        let mut blocks = Vec::new();
        let (mut j, mut jinvm) = (vec![0.0; 2 * n * JROW], vec![0.0; 2 * n * JROW]);
        for c in 0..constraints {
            let body_a = c % BODIES;
            let body_b = if split {
                let half = BODIES / 2;
                body_a - body_a % half + (body_a % half + 1 + c % (half - 1)) % half
            } else {
                (body_a + 1 + c % (BODIES - 1)) % BODIES
            };
            let row = 3 * c;
            blocks.push(Block {
                row: row as u32,
                rows: 3,
                body_a: body_a as i32,
                body_b: body_b as i32,
            });
            for (side, body) in [body_a, body_b].into_iter().enumerate() {
                let inverse_mass = 0.5 + body as f32 / BODIES as f32;
                for r in 0..3 {
                    let at = (2 * row + side * 3 + r) * JROW;
                    for lane in [0, 1, 2, 4, 5, 6] {
                        let value =
                            ((c * 13 + side * 7 + r * 5 + lane * 3) % 17) as f32 / 8.0 - 1.0;
                        j[at + lane] = value;
                        jinvm[at + lane] = value * inverse_mass;
                    }
                }
            }
        }
        Self {
            n,
            j,
            jinvm,
            blocks,
        }
    }

    fn form(&self) -> JForm<'_> {
        JForm::new(self.n, &self.j, &self.jinvm, &self.blocks, BODIES).expect("a valid J-form")
    }
}

#[test]
fn a_warm_solver_allocates_nothing() {
    let cpu = Avx2Fma::detect().expect("the test runs on a CPU with AVX2 and FMA");
    let (dense_n, constraints) = (150, 40);
    let a = banded(dense_n);
    let dense_vectors = Vectors::contacts(dense_n);
    let jacobian = Jacobian::new(constraints, false);
    let two_builds = Jacobian::new(constraints, true);
    let j_vectors = Vectors::contacts(jacobian.n);
    let mut solver = Solver::new(cpu);
    let mut scratch = JScratch::default();
    let mut parts = Parts::default();
    let mut body = BodySolver::new(cpu);
    let mut answer = vec![0.0; dense_n];

    let mut solve_all = |solver: &mut Solver, scratch: &mut JScratch, answer: &mut [f32]| {
        let mut dense = Dense::new(cpu, dense_n, &a).expect("n x n floats");
        solver
            .solve(&mut dense, &dense_vectors.problem(), answer)
            .expect("the dense problem solves");
        let mut matrix = scratch.matrix(jacobian.form(), GAME_CFM);
        solver
            .solve(&mut matrix, &j_vectors.problem(), &mut answer[..jacobian.n])
            .expect("the J-form problem solves");
        let split = parts.solve(solver, &two_builds.form(), GAME_CFM, &j_vectors.problem());
        assert_eq!(split, Split::Answered { parts: 2 });
        for jacobian in [&jacobian, &two_builds] {
            body.solve(
                &jacobian.form(),
                &j_vectors.problem(),
                GAME_CFM,
                &mut answer[..jacobian.n],
            )
            .expect("the J-form problem solves in body space");
        }
    };
    let cold = ALLOCATIONS.load(Ordering::Relaxed);
    solve_all(&mut solver, &mut scratch, &mut answer);
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    assert!(before > cold, "the counter sees the warm-up's allocations");
    for _ in 0..3 {
        solve_all(&mut solver, &mut scratch, &mut answer);
    }
    let allocations = ALLOCATIONS.load(Ordering::Relaxed) - before;
    assert_eq!(allocations, 0, "allocations in three warm rounds");
}
