use std::cell::RefCell;

use super::*;

/// The buttons' addresses: the fakes below only compare them.
const MALE: usize = 0x1000;
const FEMALE: usize = 0x2000;
const MENU_SIZE: usize = 0x220;

thread_local! {
    static SELECTED: RefCell<Vec<(usize, usize)>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "C-unwind" fn records(group: *mut u8, button: *mut c_void) {
    SELECTED.with_borrow_mut(|selected| selected.push((group as usize, button as usize)));
}

struct Menu {
    bytes: Box<[u64]>,
    /// The group's current button, then its vector's begin and end.
    group: Box<[usize; 3]>,
    _buttons: Box<[usize]>,
}

/// A character menu loaded by its update, with its gender group over `buttons`.
fn menu(buttons: &[usize]) -> Menu {
    let buttons: Box<[usize]> = buttons.into();
    let begin = buttons.as_ptr() as usize;
    let group = Box::new([0, begin, begin + buttons.len() * mem::size_of::<usize>()]);
    let mut bytes = vec![0u64; MENU_SIZE / 8].into_boxed_slice();
    let at = bytes.as_mut_ptr().cast::<u8>();
    // SAFETY: inside the menu's MENU_SIZE bytes; the pointer's place is 8-aligned in a u64 buffer.
    unsafe {
        at.add(MENU_GENDER_GROUP)
            .cast::<usize>()
            .write(group.as_ptr() as usize);
        at.add(MENU_LOADED).write(1);
    }
    Menu {
        bytes,
        group,
        _buttons: buttons,
    }
}

/// Runs the toggle after an update that found the loaded byte at `before` and loaded a character of `gender`. Returns
/// the buttons the group was asked to select.
fn after_update(menu: &mut Menu, before: u8, gender: u8) -> Vec<usize> {
    SELECTED.take();
    let toggle = Toggle { select: records };
    let at = menu.bytes.as_mut_ptr().cast::<u8>();
    // SAFETY: the test's menu, MENU_SIZE bytes, whose group and buttons outlive the call.
    unsafe {
        at.add(MENU_CHARACTER + character::GENDER).write(gender);
        toggle.after_update(at, before);
    }
    SELECTED
        .take()
        .into_iter()
        .map(|(group, button)| {
            assert_eq!(group, menu.group.as_ptr() as usize, "the menu's own group");
            button
        })
        .collect()
}

#[test]
fn the_load_selects_female_for_a_female_character() {
    assert_eq!(after_update(&mut menu(&[MALE, FEMALE]), 0, 1), [FEMALE]);
}

#[test]
fn the_load_selects_male_for_a_male_character() {
    assert_eq!(after_update(&mut menu(&[MALE, FEMALE]), 0, 0), [MALE]);
}

#[test]
fn any_gender_byte_but_zero_is_female_as_the_build_reads_it() {
    assert_eq!(after_update(&mut menu(&[MALE, FEMALE]), 0, 2), [FEMALE]);
}

#[test]
fn an_update_after_the_load_leaves_the_buttons_to_their_clicks() {
    assert_eq!(after_update(&mut menu(&[MALE, FEMALE]), 1, 1), []);
}

#[test]
fn no_group_or_another_one_is_left_alone() {
    let mut without = menu(&[MALE, FEMALE]);
    // SAFETY: inside the menu's bytes.
    unsafe {
        without
            .bytes
            .as_mut_ptr()
            .cast::<u8>()
            .add(MENU_GENDER_GROUP)
            .cast::<usize>()
            .write(0);
    }
    assert_eq!(after_update(&mut without, 0, 1), []);
    assert_eq!(after_update(&mut menu(&[MALE]), 0, 0), []);
    assert_eq!(after_update(&mut menu(&[MALE, FEMALE, 0x3000]), 0, 1), []);
    assert_eq!(after_update(&mut menu(&[MALE, 0]), 0, 1), []);
}

#[test]
fn a_group_whose_vector_starts_at_null_is_left_alone() {
    let mut null = menu(&[MALE, FEMALE]);
    null.group[1] = 0;
    null.group[2] = 2 * mem::size_of::<usize>();
    assert_eq!(after_update(&mut null, 0, 1), []);
}

#[test]
fn only_the_update_that_loads_selects() {
    assert_eq!(loaded_button(0, 1, 1), Some(1));
    assert_eq!(loaded_button(0, 1, 0), Some(0));
    assert_eq!(loaded_button(0, 0, 1), None);
    assert_eq!(loaded_button(1, 1, 1), None);
    assert_eq!(loaded_button(1, 0, 1), None);
    assert_eq!(loaded_button(0, 2, 1), Some(1));
}
