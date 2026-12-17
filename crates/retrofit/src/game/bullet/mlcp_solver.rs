//! `btMLCPSolver`, the Bullet object that forms the MLCP and calls `btDantzigSolver::solveMLCP`, as far as the J path
//! reads it: m_A and the vectors around it, the J-form createMLCPFast fills (J3, JinvM3 and each block's first row),
//! the constraint rows and the solver bodies they refer to. Also `btContactSolverInfo`, for what the formation adds
//! to A.
//!
//! The offsets follow Bullet 2.87's member order. They were read from createMLCPFast, whose digest covers its field
//! offsets. btMLCPSolver's solveMLCP wrapper reads m_solver at +0x310 and the split-impulse flag at infoGlobal +
//! 0x34; no digest pins those two.

use std::ffi::c_void;
use std::fmt;
use std::mem::offset_of;
use std::slice;

use super::{AlignedArray, DantzigSolver, MatrixX, VectorX, read_array};

/// `btSolverBody`, 0x100 bytes; only m_originalBody is declared.
#[repr(C)]
pub struct SolverBody {
    _head: [u8; 0xf0],
    original_body: *const c_void,
    _tail: [u8; 0x08],
}

impl SolverBody {
    /// Whether this solver body has a rigid body behind it. The fixed body Bullet uses for static objects has none,
    /// and createMLCPFast leaves that side of a constraint out of A.
    pub fn has_original(&self) -> bool {
        !self.original_body.is_null()
    }
}

/// `btSolverConstraint`, reached only through row pointers; only its two solver-body ids are declared.
#[repr(C)]
pub struct SolverConstraint {
    _head: [u8; 0xb0],
    body_a: i32,
    body_b: i32,
}

/// `btTypedConstraint::btConstraintInfo1`: a joint's row count, then nub.
#[repr(C)]
pub struct ConstraintInfo1 {
    rows: i32,
    _nub: i32,
}

impl ConstraintInfo1 {
    pub fn rows(&self) -> i32 {
        self.rows
    }
}

/// `btMLCPSolver`, with the members the J path reads and gaps for the rest.
#[repr(C)]
pub struct MlcpSolver {
    _vtable: *const c_void,
    /// m_tmpSolverBodyPool.
    bodies: AlignedArray<SolverBody>,
    _gap0: [u8; 0x20],
    /// m_tmpSolverNonContactConstraintPool. Only its size, the number of joint rows, is read.
    non_contact: AlignedArray<SolverConstraint>,
    _gap1: [u8; 0xa0],
    /// m_tmpConstraintSizesPool: one entry per joint.
    constraint_sizes: AlignedArray<ConstraintInfo1>,
    _gap2: [u8; 0x50],
    a: MatrixX,
    _gap3: [u8; 0x20],
    b: VectorX,
    x: VectorX,
    lo: VectorX,
    hi: VectorX,
    _gap4: [u8; 0x80],
    dependencies: AlignedArray<i32>,
    /// m_allConstraintPtrArray: one constraint per row.
    rows: AlignedArray<*const SolverConstraint>,
    /// m_solver, the btDantzigSolver whose solveMLCP gets m_A.
    solver: *mut DantzigSolver,
    _gap5: [u8; 0x08],
    /// J3: two rows of 8 floats per constraint row.
    j: MatrixX,
    _gap6: [u8; 0x20],
    /// JinvM3, shaped as J3.
    jinvm: MatrixX,
    _gap7: [u8; 0x20],
    /// ofs: the first entry of each block holds the block's first row.
    block_starts: AlignedArray<i32>,
}

/// `btContactSolverInfo`, only the fields the formation reads.
#[repr(C)]
pub struct ContactSolverInfo {
    _head: [u8; 0x0c],
    time_step: f32,
    _gap0: [u8; 0x18],
    global_cfm: f32,
    _gap1: [u8; 0x08],
    split_impulse: i32,
}

const _: () = {
    assert!(size_of::<SolverBody>() == 0x100);
    assert!(offset_of!(SolverBody, original_body) == 0xf0);
    assert!(offset_of!(SolverConstraint, body_a) == 0xb0);
    assert!(offset_of!(SolverConstraint, body_b) == 0xb4);
    assert!(size_of::<ConstraintInfo1>() == 8);
    assert!(offset_of!(MlcpSolver, bodies) == 0x008);
    assert!(offset_of!(MlcpSolver, non_contact) == 0x048);
    assert!(offset_of!(MlcpSolver, constraint_sizes) == 0x108);
    assert!(offset_of!(MlcpSolver, a) == A_OFFSET);
    assert!(offset_of!(MlcpSolver, b) == 0x1d0);
    assert!(offset_of!(MlcpSolver, x) == 0x1f0);
    assert!(offset_of!(MlcpSolver, lo) == 0x210);
    assert!(offset_of!(MlcpSolver, hi) == 0x230);
    assert!(offset_of!(MlcpSolver, dependencies) == 0x2d0);
    assert!(offset_of!(MlcpSolver, rows) == 0x2f0);
    assert!(offset_of!(MlcpSolver, solver) == 0x310);
    assert!(offset_of!(MlcpSolver, j) == 0x320);
    assert!(offset_of!(MlcpSolver, jinvm) == 0x378);
    assert!(offset_of!(MlcpSolver, block_starts) == 0x3d0);
    assert!(offset_of!(ContactSolverInfo, time_step) == 0x0c);
    assert!(offset_of!(ContactSolverInfo, global_cfm) == 0x28);
    assert!(offset_of!(ContactSolverInfo, split_impulse) == 0x34);
};

/// Where m_A sits in btMLCPSolver: createMLCPFast addresses it as rdi + 0x178.
const A_OFFSET: usize = 0x178;

/// The m_A of `solver`.
pub fn a_of(solver: *const MlcpSolver) -> *const MatrixX {
    solver.cast::<u8>().wrapping_add(A_OFFSET).cast()
}

/// The btMLCPSolver that owns `a`, assuming `a` is some solver's m_A.
pub fn solver_of(a: *const MatrixX) -> *const MlcpSolver {
    a.cast::<u8>().wrapping_sub(A_OFFSET).cast()
}

/// What createMLCPFast reads from infoGlobal for this formation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FormationSettings {
    /// `m_globalCfm / m_timeStep` as a single f32 division, as in createMLCPFast. This is added to A's diagonal.
    pub cfm: f32,
    /// When set, solveMLCP also solves a copy of A (a second problem, for split impulse).
    pub split_impulse: bool,
}

/// # Safety
/// `info` is null or points at a live btContactSolverInfo.
pub unsafe fn read_settings(info: *const ContactSolverInfo) -> Option<FormationSettings> {
    if info.is_null() {
        return None;
    }
    // SAFETY: the caller's contract; the fields are read by value.
    let (time_step, global_cfm, split_impulse) =
        unsafe { ((*info).time_step, (*info).global_cfm, (*info).split_impulse) };
    Some(FormationSettings {
        cfm: global_cfm / time_step,
        split_impulse: split_impulse != 0,
    })
}

/// The btDantzigSolver `solver` passes its m_A to.
///
/// # Safety
/// `solver` points at a live btMLCPSolver.
pub unsafe fn dantzig_of(solver: *const MlcpSolver) -> *mut DantzigSolver {
    // SAFETY: the caller's contract; the field is read by value.
    unsafe { (*solver).solver }
}

/// The two solver-body ids of the constraint `row` points at, or None for a null pointer.
///
/// # Safety
/// `row` is null or points at a live btSolverConstraint.
pub unsafe fn constraint_bodies(row: *const SolverConstraint) -> Option<(i32, i32)> {
    if row.is_null() {
        return None;
    }
    // SAFETY: the caller's contract; the fields are read by value.
    Some(unsafe { ((*row).body_a, (*row).body_b) })
}

/// A solver object's J-form as slices of the game's memory, with sizes checked.
pub struct JFormParts<'a> {
    pub n: usize,
    pub j: &'a [f32],
    pub jinvm: &'a [f32],
    /// `n` entries; the first one per block is that block's first row.
    pub block_starts: &'a [i32],
    pub rows: &'a [*const SolverConstraint],
    pub bodies: &'a [SolverBody],
    /// Rows before this one belong to joints and take their row counts from `constraint_sizes`; the rest are
    /// contacts.
    pub non_contact_rows: usize,
    pub constraint_sizes: &'a [ConstraintInfo1],
}

/// Why a solver object's J-form was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartsError {
    NullSolver,
    NoRows,
    /// m_A is not rows x rows with that many floats.
    MatrixShape,
    /// b, lo, hi, the limit dependencies or ofs is not one entry per row.
    VectorSize,
    /// J3 or JinvM3 is not two 8-float rows per constraint row.
    JShape,
    NullData,
    Misaligned,
    NoBodies,
}

impl PartsError {
    pub const ALL: [Self; 8] = [
        Self::NullSolver,
        Self::NoRows,
        Self::MatrixShape,
        Self::VectorSize,
        Self::JShape,
        Self::NullData,
        Self::Misaligned,
        Self::NoBodies,
    ];
}

impl fmt::Display for PartsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NullSolver => "no solver object",
            Self::NoRows => "no rows",
            Self::MatrixShape => "m_A is not rows x rows",
            Self::VectorSize => "a vector or ofs is not one entry per row",
            Self::JShape => "J3 or JinvM3 is not two rows of 8 per row",
            Self::NullData => "a J-form array's data is a null pointer",
            Self::Misaligned => "a J-form array's data is not aligned",
            Self::NoBodies => "no solver bodies",
        })
    }
}

/// Reads `solver`'s J-form after checking every size against its row count. x is not checked because
/// createMLCPFast sizes it only after the formation site.
///
/// # Safety
/// `solver` is null or points at a live btMLCPSolver past its formation site (m_A sized to the row count and the
/// J-form filled), and nothing writes these arrays while the parts live.
pub unsafe fn read_jform_parts<'a>(
    solver: *const MlcpSolver,
) -> Result<JFormParts<'a>, PartsError> {
    if solver.is_null() {
        return Err(PartsError::NullSolver);
    }
    // SAFETY: the caller's contract: a live object; every field is read by value through the pointer.
    let read = unsafe {
        Read {
            rows: read_array(&raw const (*solver).rows),
            a: read_matrix(&raw const (*solver).a),
            vectors: [
                &raw const (*solver).b,
                &raw const (*solver).lo,
                &raw const (*solver).hi,
            ]
            .map(|vector| read_array(&raw const (*vector).storage).0),
            dependencies: read_array(&raw const (*solver).dependencies).0,
            block_starts: read_array(&raw const (*solver).block_starts),
            j: read_matrix(&raw const (*solver).j),
            jinvm: read_matrix(&raw const (*solver).jinvm),
            bodies: read_array(&raw const (*solver).bodies),
            non_contact: read_array(&raw const (*solver).non_contact).0,
            constraint_sizes: read_array(&raw const (*solver).constraint_sizes),
        }
    };
    let n = usize::try_from(read.rows.0)
        .ok()
        .filter(|&n| n > 0)
        .ok_or(PartsError::NoRows)?;
    let rows = read.rows.0;
    let (a_rows, a_cols, (a_size, a_data)) = read.a;
    if a_rows != rows || a_cols != rows || usize::try_from(a_size).ok() != n.checked_mul(n) {
        return Err(PartsError::MatrixShape);
    }
    if read.vectors.iter().any(|&size| size != rows)
        || read.dependencies != rows
        || read.block_starts.0 != rows
    {
        return Err(PartsError::VectorSize);
    }
    let j_len = 2 * n * 8;
    for (j_rows, j_cols, (size, _)) in [read.j, read.jinvm] {
        let fits = usize::try_from(size).is_ok_and(|size| size >= j_len);
        if usize::try_from(j_rows).ok() != Some(2 * n) || j_cols != 8 || !fits {
            return Err(PartsError::JShape);
        }
    }
    let body_count = usize::try_from(read.bodies.0)
        .ok()
        .filter(|&count| count > 0)
        .ok_or(PartsError::NoBodies)?;
    let non_contact_rows = usize::try_from(read.non_contact).unwrap_or(0);
    let size_count = usize::try_from(read.constraint_sizes.0).unwrap_or(0);
    let (j_data, jinvm_data) = (read.j.2.1, read.jinvm.2.1);
    let pointers = [
        a_data as usize,
        j_data as usize,
        jinvm_data as usize,
        read.block_starts.1 as usize,
        read.rows.1 as usize,
        read.bodies.1 as usize,
    ];
    if pointers.contains(&0) || (size_count > 0 && read.constraint_sizes.1.is_null()) {
        return Err(PartsError::NullData);
    }
    let aligned = a_data.is_aligned()
        && j_data.is_aligned()
        && jinvm_data.is_aligned()
        && read.block_starts.1.is_aligned()
        && read.rows.1.is_aligned()
        && read.bodies.1.is_aligned()
        && read.constraint_sizes.1.is_aligned();
    if !aligned {
        return Err(PartsError::Misaligned);
    }
    // SAFETY: each array holds as many elements as its size says (the caller's contract: live Bullet arrays), every
    // size and data pointer was checked above, and nothing writes them meanwhile (the caller's contract).
    unsafe {
        Ok(JFormParts {
            n,
            j: slice::from_raw_parts(j_data, j_len),
            jinvm: slice::from_raw_parts(jinvm_data, j_len),
            block_starts: slice::from_raw_parts(read.block_starts.1, n),
            rows: slice::from_raw_parts(read.rows.1, n),
            bodies: slice::from_raw_parts(read.bodies.1, body_count),
            non_contact_rows,
            constraint_sizes: if size_count == 0 {
                &[]
            } else {
                slice::from_raw_parts(read.constraint_sizes.1, size_count)
            },
        })
    }
}

// Every field read_jform_parts uses, copied by value before any is checked.
struct Read {
    rows: (i32, *mut *const SolverConstraint),
    a: (i32, i32, (i32, *mut f32)),
    vectors: [i32; 3],
    dependencies: i32,
    block_starts: (i32, *mut i32),
    j: (i32, i32, (i32, *mut f32)),
    jinvm: (i32, i32, (i32, *mut f32)),
    bodies: (i32, *mut SolverBody),
    non_contact: i32,
    constraint_sizes: (i32, *mut ConstraintInfo1),
}

/// # Safety
/// `matrix` points at a live btMatrixX.
unsafe fn read_matrix(matrix: *const MatrixX) -> (i32, i32, (i32, *mut f32)) {
    // SAFETY: the caller's contract; fields are read by value.
    unsafe {
        (
            (*matrix).rows,
            (*matrix).cols,
            read_array(&raw const (*matrix).storage),
        )
    }
}

#[cfg(test)]
pub mod test_objects;
#[cfg(test)]
mod tests;
