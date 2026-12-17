//! A btMLCPSolver in test memory, laid out as the game's, holding a small J-form: three blocks over five rows and
//! three solver bodies, the last of them fixed (no original body).
//!
//! The object is boxed and its members point at the heap buffers of vectors, so m_A and the arrays keep their
//! addresses when the test value moves.

use std::mem;
use std::ptr;

use retrofit_mlcp::{Block, JForm, JScratch};

use super::super::test_objects::array_over;
use super::*;

/// The test J-form's blocks as (rows, body A id, body B id). The first JOINTS blocks are joints with their own row
/// counts; the rest are contacts of CONTACT_ROWS rows.
pub const BLOCKS: [(i32, i32, i32); 3] = [(2, 0, 1), (2, 1, 2), (1, 0, 2)];
pub const JOINTS: usize = 2;
pub const CONTACT_ROWS: u32 = 1;
pub const N: usize = 5;
pub const BODIES: usize = 3;
/// Body 2 is the fixed body. It has no original body, so the J-form leaves its sides out.
const FIXED: i32 = 2;

pub struct TestSolver {
    object: Box<MlcpSolver>,
    dantzig: Box<DantzigSolver>,
    a: Vec<f32>,
    b: Vec<f32>,
    x: Vec<f32>,
    lo: Vec<f32>,
    hi: Vec<f32>,
    dependencies: Vec<i32>,
    j: Vec<f32>,
    jinvm: Vec<f32>,
    block_starts: Vec<i32>,
    constraints: Vec<SolverConstraint>,
    row_pointers: Vec<*const SolverConstraint>,
    bodies: Vec<SolverBody>,
    sizes: Vec<ConstraintInfo1>,
    non_contact: Vec<SolverConstraint>,
}

fn j_row(seed: f32) -> [f32; 8] {
    [
        seed,
        0.5 - seed,
        0.25 * seed + 0.125,
        0.0,
        1.0 - 0.5 * seed,
        seed * seed - 0.375,
        0.75,
        0.0,
    ]
}

fn constraint(body_a: i32, body_b: i32) -> SolverConstraint {
    SolverConstraint {
        _head: [0; 0xb0],
        body_a,
        body_b,
    }
}

fn matrix_over(rows: usize, cols: usize, values: &mut Vec<f32>) -> MatrixX {
    MatrixX {
        rows: rows as i32,
        cols: cols as i32,
        _operations: 0,
        _resize_operations: 0,
        _set_elem_operations: 0,
        storage: array_over(values),
    }
}

fn vector_over(values: &mut Vec<f32>) -> VectorX {
    VectorX {
        storage: array_over(values),
    }
}

impl TestSolver {
    /// The test J-form with A formed as createMLCPFast does with `cfm`, b, lo and hi chosen so the answer is
    /// interior, and x zeroed.
    pub fn new(cfm: f32) -> Self {
        let mut j = Vec::with_capacity(2 * N * 8);
        let mut jinvm = Vec::with_capacity(2 * N * 8);
        for index in 0..2 * N {
            let row = j_row(index as f32 * 0.37 + 0.11);
            j.extend_from_slice(&row);
            // Inverse masses of 1.5. JinvM is then a scaled J, which keeps A symmetric and, with the cfm, positive
            // definite.
            jinvm.extend(row.iter().map(|value| value * 1.5));
        }
        let mut constraints = Vec::with_capacity(N);
        let mut block_starts = vec![0; N];
        let mut start = 0;
        for (c, &(rows, body_a, body_b)) in BLOCKS.iter().enumerate() {
            block_starts[c] = start;
            constraints.extend((0..rows).map(|_| constraint(body_a, body_b)));
            start += rows;
        }
        let row_pointers = constraints.iter().map(ptr::from_ref).collect();
        let bodies = (0..BODIES as i32)
            .map(|id| SolverBody {
                _head: [0; 0xf0],
                // Any non-null address stands for a rigid body.
                original_body: if id == FIXED {
                    ptr::null()
                } else {
                    ptr::dangling()
                },
                _tail: [0; 8],
            })
            .collect();
        let sizes = BLOCKS[..JOINTS]
            .iter()
            .map(|&(rows, _, _)| ConstraintInfo1 { rows, _nub: 0 })
            .collect();
        let joint_rows: i32 = BLOCKS[..JOINTS].iter().map(|&(rows, _, _)| rows).sum();
        let mut solver = Self {
            // SAFETY: every field of MlcpSolver is an integer, a float, a byte array or a raw pointer, for which
            // all-zero bytes are a value; `link` fills the members.
            object: Box::new(unsafe { mem::zeroed() }),
            dantzig: Box::new(DantzigSolver::hooked(
                super::super::test_objects::DEFAULT_LIMIT,
            )),
            a: vec![0.0; N * N],
            b: vec![0.3, -0.2, 0.5, 0.1, -0.4],
            x: vec![0.0; N],
            lo: vec![-10.0; N],
            hi: vec![10.0; N],
            dependencies: vec![-1; N],
            j,
            jinvm,
            block_starts,
            constraints,
            row_pointers,
            bodies,
            sizes,
            non_contact: (0..joint_rows).map(|_| constraint(0, 0)).collect(),
        };
        solver.link();
        solver.form(cfm);
        solver
    }

    // Points the object's members at the test buffers.
    fn link(&mut self) {
        let object = &mut *self.object;
        object.a = matrix_over(N, N, &mut self.a);
        object.b = vector_over(&mut self.b);
        object.x = vector_over(&mut self.x);
        object.lo = vector_over(&mut self.lo);
        object.hi = vector_over(&mut self.hi);
        object.dependencies = array_over(&mut self.dependencies);
        object.j = matrix_over(2 * N, 8, &mut self.j);
        object.jinvm = matrix_over(2 * N, 8, &mut self.jinvm);
        object.block_starts = array_over(&mut self.block_starts);
        object.rows = array_over(&mut self.row_pointers);
        object.constraint_sizes = array_over(&mut self.sizes);
        object.bodies = array_over(&mut self.bodies);
        object.non_contact = array_over(&mut self.non_contact);
        object.solver = &raw mut *self.dantzig;
    }

    /// Writes A as createMLCPFast forms it from the J-form with `cfm`.
    pub fn form(&mut self, cfm: f32) {
        let mut blocks = Vec::new();
        let mut a = vec![0.0; N * N];
        JScratch::default()
            .rebuild_dense(&self.expected_form(&mut blocks), cfm, &mut a)
            .expect("the test J-form is valid");
        self.a.copy_from_slice(&a);
    }

    /// The test J-form as retrofit_mlcp's view, built from the constants rather than read from the object.
    pub fn expected_form<'a>(&'a self, blocks: &'a mut Vec<Block>) -> JForm<'a> {
        blocks.clear();
        let mut start = 0;
        let original = |id: i32| if id == FIXED { -1 } else { id };
        for &(rows, body_a, body_b) in &BLOCKS {
            blocks.push(Block {
                row: start,
                rows: rows as u32,
                body_a: original(body_a),
                body_b: original(body_b),
            });
            start += rows as u32;
        }
        JForm::new(N, &self.j, &self.jinvm, blocks, BODIES).expect("the test J-form is valid")
    }

    pub fn pointer(&self) -> *const MlcpSolver {
        &raw const *self.object
    }

    pub fn a_pointer(&self) -> *const MatrixX {
        a_of(self.pointer())
    }

    pub fn dantzig(&mut self) -> *mut DantzigSolver {
        &raw mut *self.dantzig
    }

    /// The arguments createMLCPFast's caller passes to solveMLCP for this object: m_A, m_b, m_x, m_lo, m_hi and the
    /// limit dependencies.
    pub fn call(
        &mut self,
    ) -> (
        *const MatrixX,
        *const VectorX,
        *mut VectorX,
        *const VectorX,
        *const VectorX,
        *const AlignedArray<i32>,
    ) {
        let object = &raw mut *self.object;
        // SAFETY: field addresses of the live boxed object; nothing is read.
        unsafe {
            (
                &raw const (*object).a,
                &raw const (*object).b,
                &raw mut (*object).x,
                &raw const (*object).lo,
                &raw const (*object).hi,
                &raw const (*object).dependencies,
            )
        }
    }

    pub fn a(&self) -> &[f32] {
        &self.a
    }

    pub fn a_mut(&mut self) -> &mut [f32] {
        &mut self.a
    }

    pub fn x(&self) -> &[f32] {
        &self.x
    }

    pub fn x_mut(&mut self) -> &mut [f32] {
        &mut self.x
    }

    pub fn dependencies_mut(&mut self) -> &mut [i32] {
        &mut self.dependencies
    }

    pub fn block_starts_mut(&mut self) -> &mut [i32] {
        &mut self.block_starts
    }

    pub fn constraint_mut(&mut self, row: usize) -> &mut SolverConstraint {
        &mut self.constraints[row]
    }

    pub fn set_row_pointer(&mut self, row: usize, pointer: *const SolverConstraint) {
        self.row_pointers[row] = pointer;
    }

    pub fn object_mut(&mut self) -> &mut MlcpSolver {
        &mut self.object
    }
}

/// Corruptions tests apply to the object to check that it is refused.
impl MlcpSolver {
    pub fn set_row_count(&mut self, rows: i32) {
        self.rows.size = rows;
    }

    pub fn set_j_shape(&mut self, rows: i32, cols: i32) {
        self.j.rows = rows;
        self.j.cols = cols;
    }

    pub fn set_a_shape(&mut self, rows: i32, cols: i32) {
        self.a.rows = rows;
        self.a.cols = cols;
    }

    pub fn set_lo_size(&mut self, size: i32) {
        self.lo.storage.size = size;
    }

    pub fn set_body_count(&mut self, size: i32) {
        self.bodies.size = size;
    }

    pub fn set_null_jinvm(&mut self) {
        self.jinvm.storage.data = ptr::null_mut();
    }

    pub fn set_constraint_size_count(&mut self, size: i32) {
        self.constraint_sizes.size = size;
    }

    pub fn set_null_solver(&mut self) {
        self.solver = ptr::null_mut();
    }
}

impl SolverConstraint {
    pub fn set_bodies(&mut self, body_a: i32, body_b: i32) {
        self.body_a = body_a;
        self.body_b = body_b;
    }
}

/// A btContactSolverInfo with the game's step of 1/40 s and global CFM of 1e-5.
pub fn info(split_impulse: bool) -> ContactSolverInfo {
    ContactSolverInfo {
        _head: [0; 0x0c],
        time_step: 0.025,
        _gap0: [0; 0x18],
        global_cfm: 1e-5,
        _gap1: [0; 0x08],
        split_impulse: i32::from(split_impulse),
    }
}
