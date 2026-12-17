use super::test_objects::{CallPointers, DEFAULT_LIMIT, TestCall};
use super::*;

// Whether read_args accepts the call, and the reason if not.
fn read(call: &mut TestCall) -> Result<(), LayoutError> {
    let p = call.pointers();
    // SAFETY: every pointer is null or points at a live test object over its own memory.
    unsafe { read_args(p.solver, p.a, p.b, p.x, p.lo, p.hi, p.dependency) }.map(drop)
}

#[test]
fn a_well_formed_call_is_read_as_slices_of_its_own_memory() {
    let mut call = TestCall::two_rows();
    let CallPointers {
        solver,
        a,
        b,
        x,
        lo,
        hi,
        dependency,
    } = call.pointers();
    // SAFETY: live test objects over their own memory.
    let args =
        unsafe { read_args(solver, a, b, x, lo, hi, dependency) }.expect("a well-formed call");
    assert_eq!(args.a, [2.0, 0.0, 0.0, 4.0]);
    assert_eq!(args.b, [2.0, 4.0]);
    assert_eq!(args.lo, [0.0, 0.0]);
    assert_eq!(args.hi, [10.0, 10.0]);
    assert_eq!(args.dependency, [-1, -1]);
    assert_eq!(args.x, [0.0, 0.0]);
    assert_eq!(args.acceptable_limit, DEFAULT_LIMIT);
}

#[test]
fn the_answer_slice_writes_into_the_games_x() {
    let mut call = TestCall::two_rows();
    let CallPointers {
        solver,
        a,
        b,
        x,
        lo,
        hi,
        dependency,
    } = call.pointers();
    // SAFETY: live test objects over their own memory.
    let args =
        unsafe { read_args(solver, a, b, x, lo, hi, dependency) }.expect("a well-formed call");
    args.x.copy_from_slice(&[7.0, 8.0]);
    assert_eq!(call.x(), [7.0, 8.0]);
}

#[test]
fn any_null_argument_is_refused() {
    for null in 0..7 {
        let mut call = TestCall::two_rows();
        let mut p = call.pointers();
        match null {
            0 => p.solver = std::ptr::null_mut(),
            1 => p.a = std::ptr::null(),
            2 => p.b = std::ptr::null(),
            3 => p.x = std::ptr::null_mut(),
            4 => p.lo = std::ptr::null(),
            5 => p.hi = std::ptr::null(),
            _ => p.dependency = std::ptr::null(),
        }
        // SAFETY: the other pointers point at live test objects; the null one is checked first.
        let read = unsafe { read_args(p.solver, p.a, p.b, p.x, p.lo, p.hi, p.dependency) };
        assert_eq!(
            read.err(),
            Some(LayoutError::NullArgument),
            "argument {null}"
        );
    }
}

#[test]
fn a_matrix_without_rows_or_with_negative_rows_is_refused() {
    for rows in [0, -2] {
        let mut call = TestCall::two_rows();
        call.a.set_shape(rows, rows);
        assert_eq!(
            read(&mut call).err(),
            Some(LayoutError::NoRows),
            "rows {rows}"
        );
    }
}

#[test]
fn a_matrix_that_is_not_square_is_refused() {
    let mut call = TestCall::two_rows();
    call.a.set_shape(2, 1);
    assert_eq!(read(&mut call).err(), Some(LayoutError::NotSquare));
}

#[test]
fn storage_that_does_not_hold_rows_squared_is_refused() {
    let mut call = TestCall::two_rows();
    call.a.storage().set_size(3);
    assert_eq!(read(&mut call).err(), Some(LayoutError::StorageSize));
}

#[test]
fn a_vector_or_the_dependencies_of_another_size_are_refused() {
    for vector in 0..5 {
        let mut call = TestCall::two_rows();
        match vector {
            0 => call.b.storage().set_size(1),
            1 => call.x.storage().set_size(3),
            2 => call.lo.storage().set_size(0),
            3 => call.hi.storage().set_size(-1),
            _ => call.dependency.object.set_size(1),
        }
        assert_eq!(
            read(&mut call).err(),
            Some(LayoutError::VectorSize),
            "vector {vector}"
        );
    }
}

#[test]
fn null_data_in_any_array_is_refused() {
    for array in 0..6 {
        let mut call = TestCall::two_rows();
        match array {
            0 => call.a.storage().set_null_data(),
            1 => call.b.storage().set_null_data(),
            2 => call.x.storage().set_null_data(),
            3 => call.lo.storage().set_null_data(),
            4 => call.hi.storage().set_null_data(),
            _ => call.dependency.object.set_null_data(),
        }
        assert_eq!(
            read(&mut call).err(),
            Some(LayoutError::NullData),
            "array {array}"
        );
    }
}

#[test]
fn misaligned_data_in_any_array_is_refused() {
    fn shifted<T>(data: *mut T) -> *mut T {
        data.cast::<u8>().wrapping_add(1).cast()
    }
    for array in 0..6 {
        let mut call = TestCall::two_rows();
        match array {
            0 => call.a.object.storage.data = shifted(call.a.object.storage.data),
            1 => call.b.object.storage.data = shifted(call.b.object.storage.data),
            2 => call.x.object.storage.data = shifted(call.x.object.storage.data),
            3 => call.lo.object.storage.data = shifted(call.lo.object.storage.data),
            4 => call.hi.object.storage.data = shifted(call.hi.object.storage.data),
            _ => call.dependency.object.data = shifted(call.dependency.object.data),
        }
        assert_eq!(
            read(&mut call).err(),
            Some(LayoutError::Misaligned),
            "array {array}"
        );
    }
}

#[test]
fn the_game_accepts_a_start_only_strictly_inside_its_limit() {
    assert!(accepts_start(&[0.0, 999.9, -999.9], 1000.0));
    assert!(accepts_start(&[], 1000.0));
    for outside in [
        1000.0,
        -1000.0,
        1e6,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
    ] {
        assert!(!accepts_start(&[0.0, outside], 1000.0), "{outside}");
    }
    // With a NaN or non-positive limit no start fits, just as with the game's compares.
    assert!(!accepts_start(&[0.0], f32::NAN));
    assert!(!accepts_start(&[0.0], 0.0));
    assert!(!accepts_start(&[0.0], -5.0));
}

#[test]
fn an_x_sharing_memory_with_an_input_is_refused() {
    // x over A's last two floats, x over b itself, and x over the dependencies.
    let mut call = TestCall::two_rows();
    let a_tail = call.a.object.storage.data.wrapping_add(2);
    call.x.storage().data = a_tail;
    assert_eq!(read(&mut call).err(), Some(LayoutError::Overlap));

    let mut call = TestCall::two_rows();
    let b_data = call.b.object.storage.data;
    call.x.storage().data = b_data;
    assert_eq!(read(&mut call).err(), Some(LayoutError::Overlap));

    let mut call = TestCall::two_rows();
    let dependency_data = call.dependency.object.data.cast::<f32>();
    call.x.storage().data = dependency_data;
    assert_eq!(read(&mut call).err(), Some(LayoutError::Overlap));
}

#[test]
fn byte_ranges_overlap_only_when_they_share_a_byte() {
    assert!(overlaps(&(0..8), &(4..12)));
    assert!(overlaps(&(4..12), &(0..8)));
    assert!(overlaps(&(0..8), &(0..8)));
    assert!(!overlaps(&(0..8), &(8..16)));
    assert!(!overlaps(&(8..16), &(0..8)));
    assert!(!overlaps(&(0..0), &(0..8)));
}

#[test]
fn every_layout_error_has_its_own_text() {
    let texts: Vec<String> = LayoutError::ALL.iter().map(ToString::to_string).collect();
    for (i, text) in texts.iter().enumerate() {
        assert!(!text.is_empty());
        assert!(!texts[i + 1..].contains(text), "{text}");
    }
}
