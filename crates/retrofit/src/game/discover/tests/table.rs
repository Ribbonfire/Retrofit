//! Checks on the reference table the generator wrote.

use super::*;

#[test]
fn a_route_starts_only_from_a_function_before_its_own() {
    for (at, function) in FUNCTIONS.iter().enumerate() {
        if let Some(source) = route_source(&function.route) {
            assert!(source < at, "{}", function.name);
        }
    }
}

#[test]
fn each_function_has_its_own_name() {
    let names: HashSet<_> = FUNCTIONS.iter().map(|function| function.name).collect();
    assert_eq!(names.len(), FUNCTIONS.len());
}

#[test]
fn ranges_start_at_the_root_run_in_order_and_a_leaf_has_one() {
    for function in &FUNCTIONS {
        let ranges = function.ranges;
        assert_eq!(
            ranges.first().map(|range| range.0),
            Some(0),
            "{}",
            function.name
        );
        assert!(ranges.iter().all(|&(_, len)| len > 0), "{}", function.name);
        assert!(
            ranges
                .windows(2)
                .all(|pair| pair[0].0 + pair[0].1 <= pair[1].0),
            "{}",
            function.name
        );
        if function.leaf {
            assert_eq!(ranges.len(), 1, "{}", function.name);
        }
    }
}

#[test]
fn every_place_lies_inside_its_function() {
    for (name, place) in ALL {
        assert!(
            inside(FUNCTIONS[place.function].ranges, place.offset, place.len),
            "{name}"
        );
    }
}

#[test]
fn every_field_is_a_four_byte_rel32_or_displacement_inside_one_range() {
    for function in &FUNCTIONS {
        for &(at, width) in function.fields {
            assert_eq!(width, 4, "{} at {at:#x}", function.name);
            assert!(
                inside(function.ranges, at, width.into()),
                "{} at {at:#x}",
                function.name
            );
        }
        assert!(
            function
                .fields
                .windows(2)
                .all(|pair| pair[0].0 + u32::from(pair[0].1) <= pair[1].0),
            "{}",
            function.name
        );
    }
}

#[test]
fn every_rva_hashed_from_the_root_is_four_bytes_inside_one_range_and_no_field() {
    for function in &FUNCTIONS {
        for &at in function.based {
            assert!(
                inside(function.ranges, at, 4),
                "{} at {at:#x}",
                function.name
            );
            assert!(
                function
                    .fields
                    .iter()
                    .all(|&(field, width)| at + 4 <= field || field + u32::from(width) <= at),
                "{} at {at:#x}",
                function.name
            );
        }
        assert!(
            function.based.windows(2).all(|pair| pair[0] + 4 <= pair[1]),
            "{}",
            function.name
        );
    }
    let read_base: Vec<&str> = FUNCTIONS
        .iter()
        .filter(|function| !function.based.is_empty())
        .map(|function| function.name)
        .collect();
    assert_eq!(
        read_base,
        [
            FUNCTIONS[function::CONTACT_PROCESSED].name,
            FUNCTIONS[function::TRIGGER_LOOK].name,
            FUNCTIONS[function::PHYSICS_CAPTION_SELECTION].name,
            FUNCTIONS[function::ITEM_LOADER].name
        ]
    );
    for (index, function) in FUNCTIONS.iter().enumerate() {
        assert_eq!(
            function.data.is_empty(),
            ![function::ASSETS_WINDOW, function::ITEM_LOADER].contains(&index),
            "{}",
            function.name
        );
        for &at in function.data {
            assert!(inside(function.ranges, at, 4), "{at:#x}");
        }
    }
}

#[test]
fn the_tick_reads_lie_inside_the_tick_and_the_digest_zeroes_their_displacements() {
    let reader = &FUNCTIONS[TICK_COUNTERS.function];
    assert!(!TICK_COUNTERS.reads.is_empty());
    for &(at, displacement_at, len) in TICK_COUNTERS.reads {
        assert!(inside(reader.ranges, at, len.into()), "{at:#x}");
        assert!(u32::from(displacement_at) + 4 <= u32::from(len), "{at:#x}");
        assert!(
            reader
                .fields
                .contains(&(at + u32::from(displacement_at), 4)),
            "{at:#x}"
        );
    }
}

#[test]
fn the_slots_the_routes_read_are_the_ones_the_hooks_use() {
    // The vtables the features take are the ones these routes read.
    rtti_route(function::SOLVE_MLCP);
    assert!(
        matches!(
            FUNCTIONS[function::BUILD_AND_PROCESS].route,
            Route::HeldSlot {
                function: function::ADD_MANIFOLDS,
                held_at: ADD_MANIFOLDS_SLOT,
                ..
            }
        ),
        "{:?}",
        FUNCTIONS[function::BUILD_AND_PROCESS].route
    );
    assert_eq!(
        rtti_route(function::BEARING_MOTOR_UPDATE).1,
        MOTOR_UPDATE_SLOT
    );
    assert_eq!(
        rtti_route(function::BEARING_SET_MOTOR_VELOCITY).1,
        SET_MOTOR_VELOCITY_SLOT
    );
    assert_eq!(rtti_route(function::NEEDS_RESPONSE).1, NEEDS_RESPONSE_SLOT);
    assert_eq!(rtti_route(function::NUM_MANIFOLDS).1, NUM_MANIFOLDS_SLOT);
    assert_eq!(
        rtti_route(function::MANIFOLD_BY_INDEX).1,
        MANIFOLD_BY_INDEX_SLOT
    );
    assert_eq!(
        rtti_route(function::MANIFOLD_POINTER).1,
        MANIFOLD_POINTER_SLOT
    );
}
