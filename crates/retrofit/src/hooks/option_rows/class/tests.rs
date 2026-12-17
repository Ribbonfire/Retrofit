use std::ptr;

use super::*;
use crate::game::build::{DROPDOWN_CALLBACK, DROPDOWN_ROW_SIZE};
use crate::game::stored_exe::stored;
use crate::hooks::msvc::MsvcString;

unsafe extern "C" fn fake_refresh(_row: *mut c_void) {}

unsafe extern "C" fn never_called(_: *mut Callback<u8>, _: *mut MsvcString, _: *mut u8) {
    unreachable!("only written into the row")
}

unsafe extern "C" fn no_target(_: *const Callback<u8>) -> *const c_void {
    ptr::null()
}

static CALLABLE: CallbackVtable<u8> = CallbackVtable {
    copy: Callback::place,
    move_to: Callback::place_moved,
    call: never_called,
    target_type: no_target,
    delete_this: Callback::keep,
    get: Callback::get,
};

#[test]
fn an_adopted_row_has_our_vtable_and_our_callable_which_knows_the_row() {
    let vtable = Box::leak(Box::new(RowVtable {
        locator: 0x10c,
        slots: [0xd7, fake_refresh as *const () as usize],
    }));
    let mut memory = Box::new([0usize; 0x98 / 8]);
    let row = memory.as_mut_ptr().cast::<c_void>();
    let callback = CallbackOffsets {
        storage: 0x58,
        pointer: 0x38,
    };
    // SAFETY: a stand-in row of 0x98 bytes, whose function at 0x58 is empty.
    unsafe { adopt(row, callback, &CALLABLE, vtable) };
    assert_eq!(memory[0], vtable.slots.as_ptr() as usize, "our vtable");
    assert_eq!(
        memory[0x58 / 8],
        ptr::from_ref(&CALLABLE) as usize,
        "our callable"
    );
    assert_eq!(memory[0x60 / 8], row as usize, "which knows its row");
    assert_eq!(
        memory[(0x58 + 0x38) / 8],
        row as usize + 0x58,
        "and is the function's impl"
    );
    assert!(memory[1..0x58 / 8].iter().all(|&word| word == 0));
}

#[test]
fn a_function_that_does_not_fit_the_row_or_our_callable_is_refused() {
    let at = |storage, pointer| CallbackOffsets { storage, pointer };
    assert!(holds_our_callable(at(0x58, 0x38), 0x98));
    assert!(holds_our_callable(DROPDOWN_CALLBACK, DROPDOWN_ROW_SIZE));
    for (callback, size) in [
        (at(0x58, 0x38), 0x97),
        (at(0x58, 0x08), 0x98),
        (at(0x5c, 0x38), 0xa0),
        (at(0x58, 0x3c), 0xa0),
    ] {
        assert!(
            !holds_our_callable(callback, size),
            "{callback:?} in {size}"
        );
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_row_copies_its_class_whole_and_names_its_type() {
    for exe in stored() {
        let image = exe.image();
        for (vtable, class) in [
            (exe.on_off_row().on_off_vtable_rva, ".?AVOptionsItemOnOff@@"),
            (
                exe.readout_row().dropdown_vtable_rva,
                ".?AVOptionsItemDropDown@@",
            ),
        ] {
            let (copy, type_info) = vtable_copy(&image, vtable, fake_refresh).expect(exe.version);
            let slot = |rva: u32| image.read_at::<u64>(rva).expect("in .rdata") as usize;
            assert_eq!(
                copy.slots,
                [slot(vtable), fake_refresh as *const () as usize],
                "{} {class}",
                exe.version
            );
            assert_eq!(copy.locator, slot(vtable - 8), "{} {class}", exe.version);
            let name = image.rva_of(type_info as u64).expect("in the image") + 0x10;
            let section = image
                .sections()
                .and_then(|sections| {
                    sections
                        .into_iter()
                        .find(|section| section.contains(name, 1))
                })
                .expect("a section");
            assert!(
                image.has_name_in(section, name, class),
                "{} {class}",
                exe.version
            );
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_class_with_more_virtual_functions_than_the_copy_is_refused() {
    const FOUR_SLOTS: &str = ".?AV?$_Ref_count_resource@PEAVOptionsItemOnOff@@P6AXPEAV1@@Z@std@@";
    for exe in stored() {
        let image = exe.image();
        let vtable = rtti::primary_vtable(&image, FOUR_SLOTS).expect(exe.version);
        assert!(
            matches!(
                vtable_copy(&image, vtable, fake_refresh),
                Err(InstallError::Shape(_))
            ),
            "{}",
            exe.version
        );
    }
}
