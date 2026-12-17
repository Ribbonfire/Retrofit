use retrofit_mlcp::GAME_CFM;

use super::test_objects::{BODIES, JOINTS, N, TestSolver, info};
use super::*;

#[test]
fn the_test_object_reads_back_as_its_j_form() {
    let solver = TestSolver::new(GAME_CFM);
    // SAFETY: a live test object past its formation, written by no one meanwhile.
    let parts = unsafe { read_jform_parts(solver.pointer()) }.expect("well formed");
    assert_eq!(parts.n, N);
    assert_eq!((parts.j.len(), parts.jinvm.len()), (2 * N * 8, 2 * N * 8));
    assert_eq!(parts.block_starts[..3], [0, 2, 4]);
    assert_eq!(parts.rows.len(), N);
    assert_eq!(parts.bodies.len(), BODIES);
    assert_eq!(parts.non_contact_rows, 4);
    assert_eq!(parts.constraint_sizes.len(), JOINTS);
    assert_eq!(parts.constraint_sizes[1].rows(), 2);
    // SAFETY: a row pointer of the live test object.
    assert_eq!(unsafe { constraint_bodies(parts.rows[2]) }, Some((1, 2)));
    assert!(parts.bodies[0].has_original());
    assert!(!parts.bodies[2].has_original());
}

#[test]
fn each_size_or_pointer_that_disagrees_is_refused_with_its_reason() {
    type Change = fn(&mut MlcpSolver);
    let cases: [(PartsError, Change); 7] = [
        (PartsError::NoRows, |object| object.set_row_count(0)),
        (PartsError::NoRows, |object| object.set_row_count(-1)),
        (PartsError::MatrixShape, |object| object.set_a_shape(5, 4)),
        (PartsError::VectorSize, |object| object.set_lo_size(4)),
        (PartsError::JShape, |object| object.set_j_shape(10, 6)),
        (PartsError::NullData, MlcpSolver::set_null_jinvm),
        (PartsError::NoBodies, |object| object.set_body_count(0)),
    ];
    for (expected, change) in cases {
        let mut solver = TestSolver::new(GAME_CFM);
        change(solver.object_mut());
        // SAFETY: as above.
        let read = unsafe { read_jform_parts(solver.pointer()) };
        assert_eq!(read.err(), Some(expected));
    }
    // SAFETY: null is allowed.
    let null = unsafe { read_jform_parts(std::ptr::null()) };
    assert_eq!(null.err(), Some(PartsError::NullSolver));
}

#[test]
fn the_settings_give_the_games_cfm_and_the_split_impulse_flag() {
    let plain = info(false);
    // SAFETY: a live test info.
    let settings = unsafe { read_settings(&raw const plain) }.expect("not null");
    assert_eq!(
        settings.cfm.to_bits(),
        GAME_CFM.to_bits(),
        "1e-5 / 0.025 in f32"
    );
    assert!(!settings.split_impulse);
    let split = info(true);
    // SAFETY: as above.
    assert!(unsafe { read_settings(&raw const split) }.is_some_and(|s| s.split_impulse));
    // SAFETY: null is allowed.
    assert_eq!(unsafe { read_settings(std::ptr::null()) }, None);
}

#[test]
fn m_a_and_its_solver_object_find_each_other() {
    let solver = TestSolver::new(GAME_CFM);
    assert_eq!(
        solver.a_pointer() as usize,
        solver.pointer() as usize + 0x178
    );
    assert_eq!(solver_of(solver.a_pointer()), solver.pointer());
}
