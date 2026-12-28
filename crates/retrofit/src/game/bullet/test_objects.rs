//! Bullet's containers in test memory with the game's layout, and a full set of them for one solveMLCP call. Each
//! object's data pointer points into a vector's heap buffer, which stays put when the owning value moves.

use super::{AlignedArray, DantzigSolver, MatrixX, VectorX};

/// Bullet's default acceptable limit, which the test solver objects start with.
pub const DEFAULT_LIMIT: f32 = 1000.0;
/// A stand-in address for the hook's detour in HOOKED_VTABLE.
pub const TEST_DETOUR: usize = 0x5e1f_0001;
/// btDantzigSolver's vtable after hooking: slot 1, solveMLCP's, holds the detour.
pub static HOOKED_VTABLE: [usize; 2] = [0, TEST_DETOUR];

impl DantzigSolver {
    pub fn with_limit(acceptable_limit: f32) -> Self {
        Self {
            vtable: std::ptr::null(),
            acceptable_limit,
        }
    }

    /// A solver object whose vtable is HOOKED_VTABLE.
    pub fn hooked(acceptable_limit: f32) -> Self {
        Self {
            vtable: HOOKED_VTABLE.as_ptr().cast(),
            acceptable_limit,
        }
    }
}

/// An array object over `values` for code that only reads it.
pub fn array_to_read<T>(values: &[T]) -> AlignedArray<T> {
    let count = i32::try_from(values.len()).expect("test arrays are small");
    AlignedArray {
        _allocator: 1,
        size: count,
        capacity: count,
        data: values.as_ptr().cast_mut(),
        owns_memory: true,
    }
}

/// An array object over `values`' buffer.
pub fn array_over<T>(values: &mut Vec<T>) -> AlignedArray<T> {
    AlignedArray {
        _allocator: 1,
        size: i32::try_from(values.len()).expect("test arrays are small"),
        capacity: i32::try_from(values.capacity()).expect("test arrays are small"),
        data: values.as_mut_ptr(),
        owns_memory: true,
    }
}

/// The data pointer of a vector passed to a fake solveMLCP.
///
/// # Safety
/// `vector` points at a live `btVectorX`.
pub unsafe fn data_of(vector: *mut VectorX) -> *mut f32 {
    // SAFETY: the caller's contract; the field is read by value.
    unsafe { (*vector).storage.data }
}

/// Corruptions tests apply to an array to check that it is refused.
impl<T> AlignedArray<T> {
    pub fn set_size(&mut self, size: i32) {
        self.size = size;
    }

    pub fn set_null_data(&mut self) {
        self.data = std::ptr::null_mut();
    }
}

pub struct TestArray<T> {
    _values: Vec<T>,
    pub object: AlignedArray<T>,
}

impl<T: Clone> TestArray<T> {
    pub fn new(values: &[T]) -> Self {
        let mut values = values.to_vec();
        let object = array_over(&mut values);
        Self {
            _values: values,
            object,
        }
    }
}

pub struct TestVector {
    values: Vec<f32>,
    pub object: VectorX,
}

impl TestVector {
    pub fn new(values: &[f32]) -> Self {
        let mut values = values.to_vec();
        let object = VectorX {
            storage: array_over(&mut values),
        };
        Self { values, object }
    }

    pub fn storage(&mut self) -> &mut AlignedArray<f32> {
        &mut self.object.storage
    }

    pub fn values(&self) -> &[f32] {
        &self.values
    }
}

pub struct TestMatrix {
    values: Vec<f32>,
    pub object: MatrixX,
}

impl TestMatrix {
    pub fn new(rows: i32, cols: i32, values: &[f32]) -> Self {
        let mut values = values.to_vec();
        let object = MatrixX {
            rows,
            cols,
            _operations: 0,
            _resize_operations: 0,
            _set_elem_operations: 0,
            storage: array_over(&mut values),
        };
        Self { values, object }
    }

    pub fn set_shape(&mut self, rows: i32, cols: i32) {
        self.object.rows = rows;
        self.object.cols = cols;
    }

    pub fn storage(&mut self) -> &mut AlignedArray<f32> {
        &mut self.object.storage
    }

    /// The matrix object's address, valid while the test value does not move.
    pub fn pointer(&mut self) -> *mut MatrixX {
        &raw mut self.object
    }

    pub fn values(&self) -> &[f32] {
        &self.values
    }

    /// m_setElemOperations.
    pub fn operations(&self) -> i32 {
        self.object._set_elem_operations
    }

    pub fn set_operations(&mut self, count: i32) {
        self.object._set_elem_operations = count;
    }
}

/// Everything one solveMLCP call passes, in test memory.
pub struct TestCall {
    pub solver: DantzigSolver,
    pub a: TestMatrix,
    pub b: TestVector,
    pub x: TestVector,
    pub lo: TestVector,
    pub hi: TestVector,
    pub dependency: TestArray<i32>,
}

/// The raw arguments the game passes, in solveMLCP's order.
pub struct CallPointers {
    pub solver: *mut DantzigSolver,
    pub a: *const MatrixX,
    pub b: *const VectorX,
    pub x: *mut VectorX,
    pub lo: *const VectorX,
    pub hi: *const VectorX,
    pub dependency: *const AlignedArray<i32>,
}

impl TestCall {
    /// Two rows whose answer, x = (1, 1), lies inside their bounds: A = diag(2, 4), b = (2, 4), 0 <= x <= 10.
    pub fn two_rows() -> Self {
        Self::new(
            &[2.0, 0.0, 0.0, 4.0],
            &[2.0, 4.0],
            &[0.0, 0.0],
            &[10.0, 10.0],
        )
    }

    /// A problem with the n x n row-major `a`, x zeroed, no limit dependencies and Bullet's default limit.
    pub fn new(a: &[f32], b: &[f32], lo: &[f32], hi: &[f32]) -> Self {
        let n = b.len();
        let rows = i32::try_from(n).expect("test problems are small");
        Self {
            solver: DantzigSolver::with_limit(DEFAULT_LIMIT),
            a: TestMatrix::new(rows, rows, a),
            b: TestVector::new(b),
            x: TestVector::new(&vec![0.0; n]),
            lo: TestVector::new(lo),
            hi: TestVector::new(hi),
            dependency: TestArray::new(&vec![-1; n]),
        }
    }

    pub fn pointers(&mut self) -> CallPointers {
        CallPointers {
            solver: &raw mut self.solver,
            a: &raw const self.a.object,
            b: &raw const self.b.object,
            x: &raw mut self.x.object,
            lo: &raw const self.lo.object,
            hi: &raw const self.hi.object,
            dependency: &raw const self.dependency.object,
        }
    }

    pub fn x(&self) -> &[f32] {
        self.x.values()
    }
}
