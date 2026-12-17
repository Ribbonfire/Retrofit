use std::ptr;

use retrofit_mlcp::{GAME_CFM, JScratch};

use super::*;
use crate::game::bullet::mlcp_solver::test_objects::{CONTACT_ROWS, N, TestSolver};

fn locate_in(solver: &TestSolver, contact_rows: u32) -> Result<Vec<Block>, LocateError> {
    let mut blocks = Vec::new();
    // SAFETY: a live test object past its formation, written by no one meanwhile.
    unsafe { locate(solver.pointer(), contact_rows, &mut blocks) }.map(|_| ())?;
    Ok(blocks)
}

#[test]
fn the_located_j_form_rebuilds_the_formed_a_bit_for_bit() {
    let solver = TestSolver::new(GAME_CFM);
    let mut blocks = Vec::new();
    // SAFETY: as above.
    let form = unsafe { locate(solver.pointer(), CONTACT_ROWS, &mut blocks) }.expect("well formed");
    let mut rebuilt = vec![0.0; N * N];
    JScratch::default()
        .rebuild_dense(&form, GAME_CFM, &mut rebuilt)
        .expect("n x n");
    let bits = |a: &[f32]| a.iter().map(|value| value.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&rebuilt), bits(solver.a()));

    let mut expected = Vec::new();
    let _ = solver.expected_form(&mut expected);
    assert_eq!(blocks, expected, "the fixed body is left out as -1");
}

#[test]
fn contacts_take_the_rows_the_game_gave_them() {
    let solver = TestSolver::new(GAME_CFM);
    // Three rows for the one-row contact block at row 4 run past the last row.
    assert!(matches!(
        locate_in(&solver, 3),
        Err(LocateError::Form(JFormError::BlockOverrun { block: 2 }))
    ));
    assert_eq!(locate_in(&solver, 2), Err(LocateError::ContactRows(2)));
}

#[test]
fn a_walk_that_disagrees_with_the_object_is_refused_where_it_does() {
    let mut start = TestSolver::new(GAME_CFM);
    start.block_starts_mut()[1] = 3;
    assert_eq!(
        locate_in(&start, CONTACT_ROWS),
        Err(LocateError::BlockStart { block: 1 })
    );

    let mut sizes = TestSolver::new(GAME_CFM);
    sizes.object_mut().set_constraint_size_count(1);
    assert_eq!(
        locate_in(&sizes, CONTACT_ROWS),
        Err(LocateError::BlockRows { block: 1 })
    );

    let mut null_row = TestSolver::new(GAME_CFM);
    null_row.set_row_pointer(2, ptr::null());
    assert_eq!(
        locate_in(&null_row, CONTACT_ROWS),
        Err(LocateError::NullRow { row: 2 })
    );

    let mut outside = TestSolver::new(GAME_CFM);
    outside.constraint_mut(4).set_bodies(0, 7);
    assert_eq!(
        locate_in(&outside, CONTACT_ROWS),
        Err(LocateError::BodyId { block: 2 })
    );

    let mut same = TestSolver::new(GAME_CFM);
    same.constraint_mut(0).set_bodies(1, 1);
    assert!(matches!(
        locate_in(&same, CONTACT_ROWS),
        Err(LocateError::Form(JFormError::SameBody {
            block: 0,
            body: 1
        }))
    ));

    let mut no_rows = TestSolver::new(GAME_CFM);
    no_rows.object_mut().set_row_count(0);
    assert_eq!(
        locate_in(&no_rows, CONTACT_ROWS),
        Err(LocateError::Parts(PartsError::NoRows))
    );
}
