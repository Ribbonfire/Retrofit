//! Replaces `btMatrixX<float>::copyLowerToUpperTriangle` through a jump at its entry.
//!
//! createMLCPFast calls it last, on m_A, to mirror the lower triangle into the upper one. An A whose formation was
//! skipped is only ever read through its J-form and its diagonal, so its copy is skipped; every other matrix is copied
//! exactly as the game copies it.
//!
//! The game's copy (0x1141fd0) sets A[c][r] = A[r][c] for each row r < rows and column c < r, row-major with a stride
//! of cols and int index math, and bumps the int at +0x10 (Bullet's m_setElemOperations) once per element. This
//! version writes the same floats wherever the game's indices stay inside the storage, and advances the counter by the
//! same amount whether it copies or skips.
//!
//! Nothing here can panic (no slice indexing; arithmetic is checked or wrapping, or bounded by a check before it), so
//! no unwind can leave this function into the game's frames. There is no catch_unwind because the entry is
//! overwritten: there is no game copy left to fall back to.

use super::unformed::{self, Table};
use crate::game::build::FullModeSites;
use crate::game::bullet::{self, MatrixHeader, MatrixX};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::code;
use crate::stats::{self, FullCounters};

type CopyFn = unsafe extern "C" fn(*mut MatrixX);

/// Redirects copyLowerToUpperTriangle's entry here. `_pinned` keeps this function loaded for good.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`; no other thread runs the function while its entry is
/// written (`code::write_jump`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &FullModeSites,
) -> Result<(), InstallError> {
    let site = image
        .address(sites.copy_lower_to_upper.rva)
        .ok_or(InstallError::OutsideImage)?;
    let copy: CopyFn = copy_lower_to_upper;
    // SAFETY: the caller's contract. The entry is the start of a whole function, reached by calls with the matrix in
    // rcx, as this function's signature expects; after its only call site the game reads no volatile register before
    // writing it (checked in the disassembly).
    unsafe {
        code::write_jump(
            site.cast_mut(),
            &sites.copy_lower_to_upper.bytes,
            copy as usize,
        )
    }
    .map_err(InstallError::at("copyLowerToUpperTriangle's entry"))
}

// # Safety
// The game calls this on a live btMatrixX<float> that no other thread uses meanwhile.
unsafe extern "C" fn copy_lower_to_upper(matrix: *mut MatrixX) {
    // SAFETY: the caller's contract.
    unsafe { copy_or_skip(matrix, &unformed::UNFORMED, &stats::FULL) }
}

// # Safety
// As for `copy_lower_to_upper`.
unsafe fn copy_or_skip<const N: usize>(
    matrix: *mut MatrixX,
    table: &Table<N>,
    counters: &FullCounters,
) {
    // SAFETY: the caller's contract.
    let header = unsafe { bullet::matrix_header(matrix) };
    // The game's loop does nothing for a matrix with no rows.
    let Some(rows) = usize::try_from(header.rows).ok().filter(|&rows| rows > 0) else {
        return;
    };
    if table.contains(matrix as usize) {
        counters.copy_skipped.bump();
    } else {
        // SAFETY: the caller's contract: the header describes the live matrix's storage.
        unsafe { copy(header, rows) };
        counters.copy_done.bump();
    }
    // One per (row, column < row) pair, in the game's int. rows fits in an i32, so the product fits in a u64.
    let rows = rows as u64;
    let pairs = (rows * (rows - 1) / 2) as u32 as i32;
    // SAFETY: the caller's contract.
    unsafe { bullet::add_set_elem_operations(matrix, pairs) };
}

// The game's loop over a matrix of `rows` rows (at least one), with every write kept inside the storage. Floats are
// moved unaligned, as the game's loop moves them: a storage pointer the game misaligned is still copied correctly.
//
// # Safety
// `header.data` holds `header.storage_size` floats that nothing else uses meanwhile.
unsafe fn copy(header: MatrixHeader, rows: usize) {
    let (Ok(cols), Ok(len)) = (
        usize::try_from(header.cols),
        usize::try_from(header.storage_size),
    ) else {
        return;
    };
    let data = header.data;
    if data.is_null() {
        return;
    }
    if cols == rows && rows.checked_mul(rows).is_some_and(|cells| cells <= len) {
        for r in 1..rows {
            for c in 0..r {
                // SAFETY: r, c < rows, so both cells lie within the rows x rows floats of the storage.
                unsafe { move_float(data, r * rows + c, c * rows + r) };
            }
        }
        return;
    }
    let index = |row: usize, col: usize| {
        row.checked_mul(cols)?
            .checked_add(col)
            .filter(|&at| at < len)
    };
    for r in 1..rows {
        for c in 0..r {
            if let (Some(from), Some(to)) = (index(r, c), index(c, r)) {
                // SAFETY: both indices are below the storage's length.
                unsafe { move_float(data, from, to) };
            }
        }
    }
}

// # Safety
// `data` holds more than `from` floats and more than `to` floats.
unsafe fn move_float(data: *mut f32, from: usize, to: usize) {
    // SAFETY: the caller's contract; unaligned accesses have no alignment requirement.
    unsafe {
        data.add(to)
            .write_unaligned(data.add(from).read_unaligned())
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::bullet::test_objects::TestMatrix;
    use crate::hooks::optimization::unformed::Pending;

    const PENDING: Pending = Pending {
        cfm: 1.0,
        contact_rows: 1,
    };

    fn lower(n: usize) -> Vec<f32> {
        (0..n * n)
            .map(|at| if at % n < at / n { at as f32 } else { -1.0 })
            .collect()
    }

    fn mirrored(n: usize, values: &[f32]) -> Vec<f32> {
        let mut expected = values.to_vec();
        for r in 0..n {
            for c in 0..r {
                expected[c * n + r] = values[r * n + c];
            }
        }
        expected
    }

    #[test]
    fn a_formed_matrix_is_mirrored_and_counted_as_the_game_counts() {
        let (table, counters) = (Table::<2>::new(), FullCounters::new());
        let values = lower(5);
        let mut matrix = TestMatrix::new(5, 5, &values);
        matrix.set_operations(7);
        // SAFETY: a live test matrix, used by this thread only.
        unsafe { copy_or_skip(matrix.pointer(), &table, &counters) };
        assert_eq!(matrix.values(), mirrored(5, &values));
        assert_eq!(matrix.operations(), 7 + 10);
        assert_eq!(
            (counters.copy_done.get(), counters.copy_skipped.get()),
            (1, 0)
        );
    }

    #[test]
    fn an_unformed_matrix_keeps_its_floats_and_still_moves_the_counter() {
        let (table, counters) = (Table::<2>::new(), FullCounters::new());
        let values = lower(4);
        let mut matrix = TestMatrix::new(4, 4, &values);
        table
            .record(matrix.pointer() as usize, PENDING)
            .expect("room");
        // SAFETY: as above.
        unsafe { copy_or_skip(matrix.pointer(), &table, &counters) };
        assert_eq!(matrix.values(), values);
        assert_eq!(matrix.operations(), 6);
        assert!(
            table.contains(matrix.pointer() as usize),
            "the call takes the record, not the copy"
        );
        assert_eq!(
            (counters.copy_done.get(), counters.copy_skipped.get()),
            (0, 1)
        );
    }

    #[test]
    fn the_counter_wraps_as_the_games_int() {
        let (table, counters) = (Table::<2>::new(), FullCounters::new());
        let mut matrix = TestMatrix::new(3, 3, &lower(3));
        matrix.set_operations(i32::MAX - 1);
        // SAFETY: as above.
        unsafe { copy_or_skip(matrix.pointer(), &table, &counters) };
        assert_eq!(matrix.operations(), i32::MIN + 1);
    }

    #[test]
    fn odd_shapes_are_copied_only_inside_the_storage() {
        let (table, counters) = (Table::<2>::new(), FullCounters::new());
        // Three rows with a stride of two over five floats: the game's loop copies index 2 to 1, then 4 to 2, then
        // reads index 5 (row 2, column 1), past the storage, which is skipped; the counter still counts all three.
        let mut matrix = TestMatrix::new(3, 2, &[0.0, 1.0, 2.0, 3.0, 4.0]);
        // SAFETY: as above.
        unsafe { copy_or_skip(matrix.pointer(), &table, &counters) };
        assert_eq!(matrix.values(), [0.0, 2.0, 4.0, 3.0, 4.0]);
        assert_eq!(matrix.operations(), 3);

        let mut empty = TestMatrix::new(0, 0, &[]);
        // SAFETY: as above.
        unsafe { copy_or_skip(empty.pointer(), &table, &counters) };
        assert_eq!(empty.operations(), 0);
        assert_eq!(
            counters.copy_done.get(),
            1,
            "a matrix without rows is not a copy"
        );
    }

    #[test]
    fn a_misaligned_storage_is_copied_as_the_game_copies_it() {
        let values = lower(3);
        let mut bytes = vec![0u8; 1 + 4 * values.len()];
        for (at, value) in values.iter().enumerate() {
            bytes[1 + 4 * at..5 + 4 * at].copy_from_slice(&value.to_le_bytes());
        }
        let header = MatrixHeader {
            rows: 3,
            cols: 3,
            storage_size: 9,
            data: bytes[1..].as_mut_ptr().cast(),
        };
        // SAFETY: nine floats from byte 1 of a buffer used by this thread only.
        unsafe { copy(header, 3) };
        let copied: Vec<f32> = bytes[1..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&float| f32::from_le_bytes(float))
            .collect();
        assert_eq!(copied, mirrored(3, &values));
    }
}
