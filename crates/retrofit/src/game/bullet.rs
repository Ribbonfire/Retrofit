//! Bullet's containers as Scrap Mechanic's exe lays them out, and the arguments of
//! `btDantzigSolver::solveMLCP` read through them.
//!
//! The layout was read from createMLCPFast and the functions around it; createMLCPFast's digest covers its field
//! offsets, so discovery accepts no build that changed them there. Every call's sizes, data pointers and alignment
//! are checked before a slice is made from them, so a layout that stopped matching would most likely show up as
//! refused calls rather than out-of-bounds reads. It is not a proof: a misread data pointer that is non-null, aligned
//! and paired with a size equal to A's row count would still get through.

use std::ffi::c_void;
use std::fmt;
use std::mem::offset_of;
use std::ops::Range;
use std::slice;

/// `btAlignedObjectArray<T>`: an allocator tag, then the size, the capacity and the data.
#[repr(C)]
pub struct AlignedArray<T> {
    _allocator: u8,
    size: i32,
    capacity: i32,
    data: *mut T,
    owns_memory: bool,
}

impl<T> AlignedArray<T> {
    /// Returns an empty array for the game to append to, with `room`'s buffer as its storage. The vector has to outlive
    /// it. If the buffer fills up, the game moves the elements to a block of its own, which leaks, and leaves the
    /// vector's alone.
    pub fn lent(room: &mut Vec<T>) -> Self {
        Self {
            _allocator: 0,
            size: 0,
            capacity: i32::try_from(room.capacity()).unwrap_or(i32::MAX),
            data: room.as_mut_ptr(),
            owns_memory: false,
        }
    }
}

/// `btVectorX<float>`: one aligned array.
#[repr(C)]
pub struct VectorX {
    storage: AlignedArray<f32>,
}

/// `btMatrixX<float>`, row-major in one aligned array. Only the fields up to the storage are declared.
#[repr(C)]
pub struct MatrixX {
    rows: i32,
    cols: i32,
    _operations: i32,
    _resize_operations: i32,
    _set_elem_operations: i32,
    storage: AlignedArray<f32>,
}

/// `btDantzigSolver`, the object solveMLCP is called on. Only the fields up to its acceptable limit are declared.
#[repr(C)]
pub struct DantzigSolver {
    vtable: *const c_void,
    /// `m_acceptableUpperLimitSolution` (Bullet's default is 1000).
    acceptable_limit: f32,
}

/// The vtable `solver` was built with. It decides which solveMLCP a call on the object reaches.
///
/// # Safety
/// `solver` points at a live btDantzigSolver, or at another polymorphic object (its vtable is read all the same).
pub unsafe fn vtable_of(solver: *const DantzigSolver) -> usize {
    // SAFETY: the caller's contract; the field is read by value.
    unsafe { (*solver).vtable as usize }
}

const _: () = {
    assert!(offset_of!(AlignedArray<f32>, size) == 0x04);
    assert!(offset_of!(AlignedArray<f32>, capacity) == 0x08);
    assert!(offset_of!(AlignedArray<f32>, data) == 0x10);
    assert!(offset_of!(AlignedArray<f32>, owns_memory) == 0x18);
    assert!(offset_of!(MatrixX, cols) == 0x04);
    assert!(offset_of!(MatrixX, storage) + offset_of!(AlignedArray<f32>, size) == 0x1c);
    assert!(offset_of!(MatrixX, storage) + offset_of!(AlignedArray<f32>, data) == 0x28);
    // solveMLCP reads the limit at this + 8.
    assert!(offset_of!(DantzigSolver, acceptable_limit) == 0x08);
};

/// `bool btDantzigSolver::solveMLCP(const btMatrixXu& A, const btVectorXu& b, btVectorXu& x, const btVectorXu& lo,
/// const btVectorXu& hi, const btAlignedObjectArray<int>& limitDependency, int numIterations, bool useSparsity)`,
/// with `this` first. The last argument travels as its whole stack slot, so a detour passes on exactly the bits it
/// received.
pub type SolveMlcpFn = unsafe extern "C" fn(
    *mut DantzigSolver,
    *const MatrixX,
    *const VectorX,
    *mut VectorX,
    *const VectorX,
    *const VectorX,
    *const AlignedArray<i32>,
    i32,
    usize,
) -> bool;

/// One call's arguments as slices of the game's memory. They borrow it for the length of the call.
pub struct SolveArgs<'call> {
    pub a: &'call [f32],
    pub b: &'call [f32],
    pub lo: &'call [f32],
    pub hi: &'call [f32],
    pub dependency: &'call [i32],
    /// The start the game passes in, and where the answer goes.
    pub x: &'call mut [f32],
    /// The solver object's acceptable limit, read during the call.
    pub acceptable_limit: f32,
}

/// Whether the game's solveMLCP can accept a call that starts from `start`, i.e. every value lies strictly inside
/// (-limit, limit).
///
/// If not, it returns false and leaves x untouched whatever the solve produced: like Bullet's own source it checks
/// the x it was passed rather than the answer. The compiled check also rejects NaN, because the second compare jumps
/// on an unordered result.
pub fn accepts_start(start: &[f32], limit: f32) -> bool {
    start.iter().all(|&value| -limit < value && value < limit)
}

/// Why a call's arguments were rejected. Such a call goes to the game's own solver instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    NullArgument,
    NoRows,
    NotSquare,
    StorageSize,
    VectorSize,
    NullData,
    Misaligned,
    /// x's floats overlap an input's: the answer could not be written without changing the problem.
    Overlap,
}

impl LayoutError {
    pub const ALL: [Self; 8] = [
        Self::NullArgument,
        Self::NoRows,
        Self::NotSquare,
        Self::StorageSize,
        Self::VectorSize,
        Self::NullData,
        Self::Misaligned,
        Self::Overlap,
    ];
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NullArgument => "an argument is a null pointer",
            Self::NoRows => "A has no rows",
            Self::NotSquare => "A is not square",
            Self::StorageSize => "A's storage does not hold rows x rows floats",
            Self::VectorSize => "a vector's size is not A's row count",
            Self::NullData => "an array's data is a null pointer",
            Self::Misaligned => "an array's data is not aligned for its type",
            Self::Overlap => "x shares memory with an input",
        })
    }
}

/// An array's size and data, read without making a reference to the game's object.
///
/// # Safety
/// `array` points at a live `btAlignedObjectArray<T>`.
unsafe fn read_array<T>(array: *const AlignedArray<T>) -> (i32, *mut T) {
    // SAFETY: the caller's contract; the fields are read by value.
    unsafe { ((*array).size, (*array).data) }
}

/// A matrix's shape and its storage's size and data, as read at one moment.
#[derive(Clone, Copy, Debug)]
pub struct MatrixHeader {
    pub rows: i32,
    pub cols: i32,
    pub storage_size: i32,
    pub data: *mut f32,
}

/// # Safety
/// `matrix` points at a live `btMatrixX<float>`.
pub unsafe fn matrix_header(matrix: *const MatrixX) -> MatrixHeader {
    // SAFETY: the caller's contract; the fields are read by value.
    let (rows, cols, (storage_size, data)) = unsafe {
        (
            (*matrix).rows,
            (*matrix).cols,
            read_array(&raw const (*matrix).storage),
        )
    };
    MatrixHeader {
        rows,
        cols,
        storage_size,
        data,
    }
}

/// Adds `count` to the matrix's `m_setElemOperations`, wrapping as the game's int does.
///
/// # Safety
/// `matrix` points at a live `btMatrixX<float>` that no other thread writes meanwhile.
pub unsafe fn add_set_elem_operations(matrix: *mut MatrixX, count: i32) {
    // SAFETY: the caller's contract; the field is read and written by value.
    unsafe {
        let field = &raw mut (*matrix)._set_elem_operations;
        *field = (*field).wrapping_add(count);
    }
}

// A matrix's row count and cell count, once it is square with storage for every cell.
fn square(header: &MatrixHeader) -> Result<(usize, usize), LayoutError> {
    let n = usize::try_from(header.rows)
        .ok()
        .filter(|&n| n > 0)
        .ok_or(LayoutError::NoRows)?;
    if header.cols != header.rows {
        return Err(LayoutError::NotSquare);
    }
    let cells = n.checked_mul(n).ok_or(LayoutError::StorageSize)?;
    if usize::try_from(header.storage_size).ok() != Some(cells) {
        return Err(LayoutError::StorageSize);
    }
    Ok((n, cells))
}

/// The storage of the square matrix at `a`, to be written whole.
///
/// # Safety
/// `a` is null or points at a live `btMatrixX<float>` whose storage holds as many floats as its size says, and
/// nothing else reads or writes that storage while the slice lives.
pub unsafe fn matrix_storage_mut<'call>(
    a: *const MatrixX,
) -> Result<&'call mut [f32], LayoutError> {
    if a.is_null() {
        return Err(LayoutError::NullArgument);
    }
    // SAFETY: the caller's contract.
    let header = unsafe { matrix_header(a) };
    let (_, cells) = square(&header)?;
    if header.data.is_null() {
        return Err(LayoutError::NullData);
    }
    if !header.data.is_aligned() {
        return Err(LayoutError::Misaligned);
    }
    // SAFETY: the storage holds `cells` floats (checked above against its size, the caller's contract), its data is
    // non-null and aligned, and nothing else touches it meanwhile (the caller's contract).
    Ok(unsafe { slice::from_raw_parts_mut(header.data, cells) })
}

/// The arguments of the solveMLCP call that passed these pointers, once every size agrees with A's row count.
///
/// # Safety
/// The pointers are the ones the game passed to solveMLCP, read during that call. Each points at a live object of
/// its type or is null, and nothing else reads or writes the arrays while the returned slices live.
pub unsafe fn read_args<'call>(
    solver: *const DantzigSolver,
    a: *const MatrixX,
    b: *const VectorX,
    x: *mut VectorX,
    lo: *const VectorX,
    hi: *const VectorX,
    dependency: *const AlignedArray<i32>,
) -> Result<SolveArgs<'call>, LayoutError> {
    if solver.is_null()
        || a.is_null()
        || b.is_null()
        || x.is_null()
        || lo.is_null()
        || hi.is_null()
        || dependency.is_null()
    {
        return Err(LayoutError::NullArgument);
    }
    // SAFETY: the caller's contract: live objects of these types; fields are read by value.
    let acceptable_limit = unsafe { (*solver).acceptable_limit };
    // SAFETY: as above.
    let header = unsafe { matrix_header(a) };
    // SAFETY: as above.
    let vectors = unsafe {
        [b, x.cast_const(), lo, hi].map(|vector| read_array(&raw const (*vector).storage))
    };
    // SAFETY: as above.
    let (dependency_size, dependency_data) = unsafe { read_array(dependency) };

    let (n, cells) = square(&header)?;
    let (rows, a_data) = (header.rows, header.data);
    if vectors.iter().any(|&(size, _)| size != rows) || dependency_size != rows {
        return Err(LayoutError::VectorSize);
    }
    let [(_, b_data), (_, x_data), (_, lo_data), (_, hi_data)] = vectors;
    if a_data.is_null()
        || dependency_data.is_null()
        || vectors.iter().any(|(_, data)| data.is_null())
    {
        return Err(LayoutError::NullData);
    }
    if !(a_data.is_aligned()
        && dependency_data.is_aligned()
        && vectors.iter().all(|(_, data)| data.is_aligned()))
    {
        return Err(LayoutError::Misaligned);
    }
    let x_range = byte_range(x_data, n);
    let inputs = [
        byte_range(a_data, cells),
        byte_range(b_data, n),
        byte_range(lo_data, n),
        byte_range(hi_data, n),
        byte_range(dependency_data, n),
    ];
    if inputs.iter().any(|input| overlaps(input, &x_range)) {
        return Err(LayoutError::Overlap);
    }
    // SAFETY: each array holds as many elements as its size says (the caller's contract: live Bullet arrays), every
    // size was checked against n and every data pointer for null and alignment above, x overlaps no input, and
    // nothing else touches them during the call (the caller's contract).
    unsafe {
        Ok(SolveArgs {
            a: slice::from_raw_parts(a_data, cells),
            b: slice::from_raw_parts(b_data, n),
            lo: slice::from_raw_parts(lo_data, n),
            hi: slice::from_raw_parts(hi_data, n),
            dependency: slice::from_raw_parts(dependency_data, n),
            x: slice::from_raw_parts_mut(x_data, n),
            acceptable_limit,
        })
    }
}

fn byte_range<T>(data: *const T, len: usize) -> Range<usize> {
    let start = data as usize;
    start..start.saturating_add(len.saturating_mul(size_of::<T>()))
}

fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

pub mod compound;
pub mod contact;
pub mod convex;
pub mod dbvt;
pub mod ghost;
pub mod islands;
pub mod mlcp_solver;
pub mod question;
pub mod row_solver;
pub mod shape;
pub mod sweep;
#[cfg(test)]
pub mod test_objects;
#[cfg(test)]
mod tests;
