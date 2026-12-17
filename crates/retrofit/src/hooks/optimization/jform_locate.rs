//! Reads the J-form createMLCPFast leaves in a btMLCPSolver as a `retrofit_mlcp::JForm`: J3 and JinvM3 with one block
//! per constraint, walked the way createMLCPFast walks them.
//!
//! A block starts at the row its ofs entry names. A joint's block has as many rows as its constraint-sizes entry says;
//! a contact's has the rows the game gave every contact in this formation. A block's bodies come from the constraint
//! of its first row, and a body with no rigid body behind it (the fixed body) is left out, as the formation leaves it
//! out of A.

use std::fmt;

use retrofit_mlcp::{Block, JForm, JFormError};

use crate::game::bullet::mlcp_solver::{self, JFormParts, MlcpSolver, PartsError};

/// Why a solver object's J-form could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocateError {
    Parts(PartsError),
    /// The game's numContactRows is neither 1 nor 3.
    ContactRows(u32),
    /// A block's ofs entry is not the row the walk reached.
    BlockStart {
        block: usize,
    },
    /// A joint's constraint-sizes entry is missing or not positive.
    BlockRows {
        block: usize,
    },
    NullRow {
        row: usize,
    },
    /// A constraint names a solver body outside the pool.
    BodyId {
        block: usize,
    },
    Form(JFormError),
}

impl fmt::Display for LocateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parts(error) => error.fmt(f),
            Self::ContactRows(rows) => write!(f, "{rows} rows per contact"),
            Self::BlockStart { block } => {
                write!(f, "block {block}'s ofs entry is not its first row")
            }
            Self::BlockRows { block } => write!(f, "joint block {block} has no row count"),
            Self::NullRow { row } => write!(f, "row {row} has no constraint"),
            Self::BodyId { block } => write!(f, "block {block} names a body outside the pool"),
            Self::Form(error) => error.fmt(f),
        }
    }
}

/// The J-form of `solver`, whose contacts have `contact_rows` rows each, with its blocks written into `blocks`.
///
/// # Safety
/// As for [`mlcp_solver::read_jform_parts`]: `solver` is null or a live btMLCPSolver past its formation site, and
/// nothing writes its arrays while the J-form lives.
pub unsafe fn locate<'a>(
    solver: *const MlcpSolver,
    contact_rows: u32,
    blocks: &'a mut Vec<Block>,
) -> Result<JForm<'a>, LocateError> {
    // SAFETY: the caller's contract.
    let parts = unsafe { mlcp_solver::read_jform_parts(solver) }.map_err(LocateError::Parts)?;
    if !matches!(contact_rows, 1 | 3) {
        return Err(LocateError::ContactRows(contact_rows));
    }
    // SAFETY: the caller's contract covers the constraints the row pointers name.
    unsafe { walk_blocks(&parts, contact_rows, blocks) }?;
    JForm::new(parts.n, parts.j, parts.jinvm, blocks, parts.bodies.len()).map_err(LocateError::Form)
}

// # Safety
// Every non-null row pointer in `parts` names a live btSolverConstraint.
unsafe fn walk_blocks(
    parts: &JFormParts,
    contact_rows: u32,
    blocks: &mut Vec<Block>,
) -> Result<(), LocateError> {
    blocks.clear();
    let mut row = 0;
    // Every block has at least one row, so the block index stays below the row index, and both stay below n.
    while row < parts.n {
        let block = blocks.len();
        if usize::try_from(parts.block_starts[block]).ok() != Some(row) {
            return Err(LocateError::BlockStart { block });
        }
        let rows = if row < parts.non_contact_rows {
            parts
                .constraint_sizes
                .get(block)
                .and_then(|sizes| u32::try_from(sizes.rows()).ok())
                .filter(|&rows| rows > 0)
                .ok_or(LocateError::BlockRows { block })?
        } else {
            contact_rows
        };
        // SAFETY: the caller's contract.
        let (body_a, body_b) = unsafe { mlcp_solver::constraint_bodies(parts.rows[row]) }
            .ok_or(LocateError::NullRow { row })?;
        let side = |id: i32| match usize::try_from(id)
            .ok()
            .and_then(|index| parts.bodies.get(index))
        {
            Some(body) if body.has_original() => Ok(id),
            Some(_) => Ok(-1),
            None => Err(LocateError::BodyId { block }),
        };
        blocks.push(Block {
            row: row as u32,
            rows,
            body_a: side(body_a)?,
            body_b: side(body_b)?,
        });
        row += rows as usize;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
