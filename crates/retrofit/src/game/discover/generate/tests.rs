use super::{Masks, leaf_extent, masks};
use crate::game::discover::pdata::FunctionTable;
use crate::game::test_image::{RDATA, TEXT, TestImage};

const RANGE: u32 = 0x20;
const TABLE: u32 = 0x18;

// A switch as MSVC builds one: the image base by `lea rdx, [rip + disp]`, the case's RVA from the table by
// `mov ecx, [rdx + rax*4 + table]`, `add rcx, rdx; jmp rcx`, two cases of `ret`, padding, then the table of
// `entries`, at `table` from the root, to the range's end.
fn switch(table: u32, entries: [u32; 2]) -> TestImage {
    let mut image = TestImage::new();
    let base_from_next = 0u32.wrapping_sub(TEXT + 7);
    image.put(TEXT, &[0x48, 0x8d, 0x15]);
    image.put_u32(TEXT + 3, base_from_next);
    image.put(TEXT + 7, &[0x8b, 0x8c, 0x82]);
    image.put_u32(TEXT + 0xa, TEXT + table);
    image.put(
        TEXT + 0xe,
        &[0x48, 0x01, 0xd1, 0xff, 0xe1, 0xc3, 0xc3, 0xcc, 0xcc, 0xcc],
    );
    image.put_u32(TEXT + TABLE, TEXT + entries[0]);
    image.put_u32(TEXT + TABLE + 4, TEXT + entries[1]);
    image
}

fn masks_of(image: &TestImage) -> Masks {
    masks(&image.image(), TEXT, &[(0, RANGE)], true)
}

#[test]
fn a_jump_table_is_hashed_from_the_root_with_the_read_that_indexes_it() {
    let found = masks_of(&switch(TABLE, [0x13, 0x14]));
    assert_eq!(
        found,
        Masks {
            fields: vec![(0x3, 4)],
            based: vec![0xa, TABLE, TABLE + 4],
            data: Vec::new(),
        }
    );
}

#[test]
fn a_data_tables_read_is_hashed_from_the_first_tables() {
    let mut image = TestImage::new();
    // mov ecx, [rdx + rax*4 + table]; mov ecx, [rdx + rax*4 + table + 0x40]; mov ecx, [rdx + 0x7fffff00]; ret
    for (at, displacement) in [(0, RDATA + 0x10), (7, RDATA + 0x50)] {
        image.put(TEXT + at, &[0x8b, 0x8c, 0x82]);
        image.put_u32(TEXT + at + 3, displacement);
    }
    image.put(TEXT + 14, &[0x8b, 0x8a]);
    image.put_u32(TEXT + 16, 0x7fff_ff00);
    image.put(TEXT + 20, &[0xc3]);
    assert_eq!(
        masks(&image.image(), TEXT, &[(0, 21)], true),
        Masks {
            data: vec![3, 10],
            ..Masks::default()
        }
    );
}

#[test]
#[should_panic(expected = "outside the function")]
fn a_jump_table_entry_outside_the_function_is_refused() {
    masks_of(&switch(TABLE, [0x13, 0x100]));
}

#[test]
#[should_panic(expected = "runs into the jump table")]
fn an_instruction_running_into_the_jump_table_is_refused() {
    // The table would start inside `jmp rcx` (0x11..0x13).
    masks_of(&switch(0x12, [0x13, 0x14]));
}

#[test]
#[should_panic(expected = "not a disp32 before its table")]
fn a_jump_table_before_its_read_is_refused() {
    masks_of(&switch(0x2, [0x13, 0x14]));
}

#[test]
#[should_panic(expected = "the image base is read")]
fn a_function_the_spec_does_not_list_may_not_read_the_image_base() {
    masks(
        &switch(TABLE, [0x13, 0x14]).image(),
        TEXT,
        &[(0, RANGE)],
        false,
    );
}

// A function listed in .pdata past the leaf, and a spot inside the leaf's window that starts no function; each holds a
// `ret`.
const FUNCTION: u32 = TEXT + 0x100;
const INSIDE: u32 = TEXT + 0x20;
const UNWIND: u32 = RDATA + 0x100;

// A leaf whose last jump an earlier branch jumps past: `je L; jmp target; L: ret`, as PlayState's lifted handler ends.
fn leaf_jumping_to(target: u32) -> TestImage {
    let mut image = TestImage::new();
    image.put(TEXT, &[0x74, 0x05, 0xe9]);
    image.put_u32(TEXT + 3, target.wrapping_sub(TEXT + 7));
    image.put(TEXT + 7, &[0xc3]);
    image.put(INSIDE, &[0xc3]);
    image.put(FUNCTION, &[0xc3]);
    image.put(UNWIND, &[0x01]);
    image.put_function_table(RDATA, &[[FUNCTION, FUNCTION + 1, UNWIND]]);
    image
}

fn extent(image: &TestImage) -> u32 {
    let image = image.image();
    let table = FunctionTable::of(&image).expect("a table");
    leaf_extent(&image, &table, TEXT)
}

#[test]
fn a_tail_jump_to_a_listed_function_leaves_the_leaf_to_end_at_its_ret() {
    assert_eq!(extent(&leaf_jumping_to(FUNCTION)), 8);
}

#[test]
fn a_jump_to_no_functions_start_carries_the_leaf_on_to_it() {
    assert_eq!(extent(&leaf_jumping_to(INSIDE)), INSIDE - TEXT + 1);
}
