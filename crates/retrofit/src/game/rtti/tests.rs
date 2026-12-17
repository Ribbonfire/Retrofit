use super::*;
use crate::game::test_image::{DATA, INITIALIZED_DATA, RDATA, TEXT, TestImage};

const CLASS: &str = ".?AVbtDantzigSolver@@";
const DESCRIPTOR: u32 = DATA;
const LOCATOR: u32 = RDATA;
const META: u32 = RDATA + 0x100;
const VTABLE: u32 = META + 8;
const SOLVE: u32 = TEXT + 0x100;

// The class's descriptor, locator and vtable (destructor, then solveMLCP).
fn with_solver() -> TestImage {
    let mut image = TestImage::new();
    image.put_type_descriptor(DESCRIPTOR, CLASS);
    image.put_locator(LOCATOR, 0, DESCRIPTOR);
    image.put_pointer(META, LOCATOR);
    image.put_pointer(VTABLE, TEXT);
    image.put_pointer(VTABLE + 8, SOLVE);
    image
}

#[test]
fn finds_the_vtable_after_the_pointer_to_the_locator() {
    let fake = with_solver();
    assert_eq!(primary_vtable(&fake.image(), CLASS), Ok(VTABLE));
    assert_eq!(slot_rva(VTABLE, 1), Some(VTABLE + 8));
    assert_eq!(slot_rva(u32::MAX - 4, 1), None);
}

#[test]
fn other_classes_secondary_vtables_and_longer_names_are_not_the_class() {
    let mut fake = with_solver();
    // A class whose name only starts like ours, with its own locator and vtable.
    fake.put_type_descriptor(DATA + 0x80, ".?AVbtDantzigSolver@@X");
    fake.put_locator(LOCATOR + 0x20, 0, DATA + 0x80);
    fake.put_pointer(META + 0x40, LOCATOR + 0x20);
    // A secondary vtable of our class (offset 8 in the complete object).
    fake.put_locator(LOCATOR + 0x40, 8, DESCRIPTOR);
    fake.put_pointer(META + 0x80, LOCATOR + 0x40);
    assert_eq!(primary_vtable(&fake.image(), CLASS), Ok(VTABLE));
}

#[test]
fn a_locator_must_point_at_itself() {
    let mut fake = with_solver();
    fake.put_u32(LOCATOR + 20, LOCATOR + 4);
    assert_eq!(
        primary_vtable(&fake.image(), CLASS),
        Err(VtableError::NoLocator)
    );
}

#[test]
fn two_primary_locators_or_no_single_vtable_are_refused() {
    let mut twice = with_solver();
    twice.put_locator(LOCATOR + 0x20, 0, DESCRIPTOR);
    assert_eq!(
        primary_vtable(&twice.image(), CLASS),
        Err(VtableError::ManyLocators(2))
    );

    let mut no_vtable = with_solver();
    no_vtable.put(META, &[0; 8]);
    assert_eq!(
        primary_vtable(&no_vtable.image(), CLASS),
        Err(VtableError::VtableCount(0))
    );

    let mut two_vtables = with_solver();
    two_vtables.put_pointer(META + 0x40, LOCATOR);
    assert_eq!(
        primary_vtable(&two_vtables.image(), CLASS),
        Err(VtableError::VtableCount(2))
    );
}

#[test]
fn an_rdata_whose_header_denies_reading_is_named_as_missing() {
    let mut fake = with_solver();
    fake.set_characteristics(RDATA, INITIALIZED_DATA);
    assert_eq!(
        primary_vtable(&fake.image(), CLASS),
        Err(VtableError::NoReadOnlyData)
    );
}
