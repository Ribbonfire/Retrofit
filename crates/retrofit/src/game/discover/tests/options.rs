//! Stored exes changed where the options pages' rows read them.

use super::*;

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_caption_select_turns_off_the_readout_row_alone() {
    for exe in stored() {
        let select = exe.readout_row().select.rva;
        let found = mutant(exe, |image| {
            // sub rsp, 0xc0 becomes sub rsp, 0xc8.
            assert_eq!(image.read_at::<u8>(select + 0xe), Some(0xc0));
            vec![(select + 0xe, vec![0xc8])]
        });
        assert_eq!(
            changed(&exe.discovery, &found),
            ["readout row"],
            "{}",
            exe.version
        );
        assert_eq!(
            found.readout_row,
            missing(
                name(function::DROPDOWN_CAPTION_SELECT),
                Why::Changed(select)
            )
        );
        assert_eq!(found.accepted, FUNCTIONS.len() - 1);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_detoured_physics_row_push_turns_off_the_pages_rows_alone() {
    for exe in stored() {
        let site = exe.page_rows().physics_row_push.rva;
        // The call reaches 2 GB on, outside the exe, where another module's detour would lie.
        let mut target = 0;
        let found = mutant(exe, |image| {
            target = image.base() as u64 + u64::from(site) + 5 + i32::MAX as u64;
            vec![(site + 1, i32::MAX.to_le_bytes().to_vec())]
        });
        // The Display page pushes our rows through the same function.
        assert_eq!(
            changed(&exe.discovery, &found),
            ["page rows", "display page"],
            "{}",
            exe.version
        );
        assert_eq!(
            found.page_rows,
            missing(name(function::ROW_PUSH), Why::BranchOut { site, target })
        );
        // The digest zeroes the call's target, so the page's build is still accepted.
        assert_eq!(found.accepted, FUNCTIONS.len() - 1);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_detoured_fit_of_the_display_page_turns_off_its_rows_alone() {
    for exe in stored() {
        let site = exe.display_page().fit_call.rva;
        let mut target = 0;
        let found = mutant(exe, |image| {
            target = image.base() as u64 + u64::from(site) + 5 + i32::MAX as u64;
            vec![(site + 1, i32::MAX.to_le_bytes().to_vec())]
        });
        assert_eq!(
            changed(&exe.discovery, &found),
            ["display page"],
            "{}",
            exe.version
        );
        assert_eq!(
            found.display_page,
            missing(name(function::PAGE_FIT), Why::BranchOut { site, target })
        );
        // The digest zeroes the call's target, so the page's build is still accepted.
        assert_eq!(found.accepted, FUNCTIONS.len() - 1);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_hooked_on_off_refresh_slot_turns_off_the_on_off_row_alone() {
    const HOOK: u64 = 0x7ff8_0000_5000;
    let (_, refresh_slot) = rtti_route(function::ON_OFF_REFRESH);
    for exe in stored() {
        let vtable = exe.on_off_row().on_off_vtable_rva;
        let slot = rtti::slot_rva(vtable, refresh_slot).expect("a slot");
        let found = mutant(exe, |_| vec![(slot, HOOK.to_le_bytes().to_vec())]);
        assert_eq!(
            changed(&exe.discovery, &found),
            ["On/Off row"],
            "{}",
            exe.version
        );
        assert_eq!(
            found.on_off_row,
            missing(name(function::ON_OFF_REFRESH), Why::SlotHolds(HOOK))
        );
        // Refresh, and the look setter reached through it.
        assert_eq!(found.accepted, FUNCTIONS.len() - 2);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_hooked_dropdown_or_holder_slot_turns_off_the_readout_row_alone() {
    const HOOK: u64 = 0x7ff8_0000_b000;
    type Vtable = fn(&ReadoutRowSites) -> u32;
    let cases: [(usize, Vtable); 2] = [
        (function::DROPDOWN_DESTRUCTOR, |sites| {
            sites.dropdown_vtable_rva
        }),
        (function::HOLDER_CLONE, |sites| sites.holder_vtable_rva),
    ];
    for (function, vtable) in cases {
        let (_, slot) = rtti_route(function);
        for exe in stored() {
            let slot = rtti::slot_rva(vtable(exe.readout_row()), slot).expect("a slot");
            let found = mutant(exe, |_| vec![(slot, HOOK.to_le_bytes().to_vec())]);
            assert_eq!(
                changed(&exe.discovery, &found),
                ["readout row"],
                "{}",
                exe.version
            );
            assert_eq!(
                found.readout_row,
                missing(name(function), Why::SlotHolds(HOOK))
            );
            assert_eq!(found.accepted, FUNCTIONS.len() - 1);
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_detoured_call_or_load_on_the_readout_rows_routes_turns_off_the_readout_row_alone() {
    let routed = [
        function::DROPDOWN_FACTORY,
        function::DROPDOWN_CONSTRUCTOR,
        function::DROPDOWN_MAKER,
        function::DROPDOWN_ADD_ITEM,
        function::DROPDOWN_ON_SELECT,
    ];
    for exe in stored() {
        let roots = routes::find_all(&exe.image());
        for function in routed {
            // The operand's offset in the instruction: a call's rel32 after its opcode, a lea's disp32 after REX,
            // opcode and ModRM.
            let (source, offset, operand) = match FUNCTIONS[function].route {
                Route::CallIn { function, offset } => (function, offset, 1),
                Route::LeaIn { function, offset } => (function, offset, 3),
                ref other => panic!("{} is reached by {other:?}", name(function)),
            };
            let site = roots[source].expect("the route's start").root + offset;
            // The target lands 2 GB on, outside the exe, where another module's code would lie.
            let mut target = 0;
            let found = mutant(exe, |image| {
                target = image.base() as u64 + u64::from(site + operand + 4) + i32::MAX as u64;
                vec![(site + operand, i32::MAX.to_le_bytes().to_vec())]
            });
            let why = if operand == 1 {
                Why::BranchOut { site, target }
            } else {
                Why::LeaOut { site, target }
            };
            assert_eq!(
                changed(&exe.discovery, &found),
                ["readout row"],
                "{} {}",
                exe.version,
                name(function)
            );
            assert_eq!(found.readout_row, missing(name(function), why));
            // The digest zeroes the operand, so the function holding it is still accepted.
            assert!(found.accepted < FUNCTIONS.len(), "{}", name(function));
        }
    }
}

// The readout's row is made with the sizes and offsets of `build::readout_row`.
#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_row_function_using_another_size_or_offset_turns_off_the_readout_row_alone() {
    let cases = vec![
        // mov ecx, 0xa8 before the factory's allocation; the constructor is reached through the factory, and the
        // click handler through the constructor
        (
            function::DROPDOWN_FACTORY,
            with_constant(&[0xb9], DROPDOWN_ROW_SIZE, 4),
            1,
            3,
        ),
        // mov edx, 0xa8 before the destructor's sized delete
        (
            function::DROPDOWN_DESTRUCTOR,
            with_constant(&[0xba], DROPDOWN_ROW_SIZE, 4),
            1,
            1,
        ),
        // lea rdi, [rsi + 0x68], the row's std::function (the click handler goes with the constructor)
        (
            function::DROPDOWN_CONSTRUCTOR,
            with_constant(&[0x48, 0x8d, 0x7e], DROPDOWN_CALLBACK.storage, 1),
            3,
            2,
        ),
        // mov [rdi + 0x38], r13, its impl pointer
        (
            function::DROPDOWN_CONSTRUCTOR,
            with_constant(&[0x4c, 0x89, 0x6f], DROPDOWN_CALLBACK.pointer, 1),
            3,
            2,
        ),
        // mov ecx, 0x10 before the clone's allocation
        (
            function::HOLDER_CLONE,
            with_constant(&[0xb9], HOLDER_SIZE, 4),
            1,
            1,
        ),
        // mov [rax + 8], ecx, the value the clone copies
        (
            function::HOLDER_CLONE,
            with_constant(&[0x89, 0x48], HOLDER_VALUE_OFFSET, 1),
            2,
            1,
        ),
    ];
    change_each_constant(cases, "readout row", |found| {
        found.readout_row.as_ref().err()
    });
}
