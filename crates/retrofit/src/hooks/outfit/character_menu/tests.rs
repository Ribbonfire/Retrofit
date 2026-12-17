use std::cell::{Cell, RefCell};
use std::ffi::c_void;

use super::*;
use crate::game::build::MENU_GENDER_GROUP;

const MENU_SIZE: usize = 0x220;
const BUTTONS: [usize; 2] = [0x1000, 0x2000];

thread_local! {
    static REQUESTED: Cell<bool> = const { Cell::new(false) };
    static TRIPPED: Cell<bool> = const { Cell::new(false) };
    /// Whether the game postpones its load.
    static PUT_OFF: Cell<bool> = const { Cell::new(false) };
    static LOADS: Cell<u32> = const { Cell::new(0) };
    static SELECTED: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

/// The game's update: loads while the loaded byte is 0, then sets it.
unsafe extern "C-unwind" fn loads_once(menu: *mut u8) {
    // SAFETY: the test's menu, MENU_SIZE bytes.
    unsafe {
        if menu.add(MENU_LOADED).read() == 0 && !PUT_OFF.get() {
            LOADS.set(LOADS.get() + 1);
            menu.add(MENU_LOADED).write(1);
        }
    }
}

unsafe extern "C-unwind" fn records(_group: *mut u8, button: *mut c_void) {
    SELECTED.with_borrow_mut(|selected| selected.push(button as usize));
}

struct Menu {
    bytes: Box<[u64]>,
    _group: Box<[usize; 3]>,
}

impl Menu {
    /// A menu whose (male) character the game has not loaded yet.
    fn new() -> Self {
        let begin = BUTTONS.as_ptr() as usize;
        let group = Box::new([0, begin, begin + mem::size_of_val(&BUTTONS)]);
        let mut bytes = vec![0u64; MENU_SIZE / 8].into_boxed_slice();
        bytes[MENU_GENDER_GROUP / 8] = group.as_ptr() as u64;
        Self {
            bytes,
            _group: group,
        }
    }

    /// Runs one frame and returns how many loads it made and the buttons selected.
    fn frame(&mut self, gender_toggle: bool) -> (u32, Vec<usize>) {
        LOADS.set(0);
        let hook = Hook {
            game_update: loads_once,
            toggle: gender_toggle.then_some(Toggle { select: records }),
            read_again: || REQUESTED.replace(false),
            tripped: || TRIPPED.get(),
        };
        // SAFETY: the test's menu, whose group and buttons outlive the call.
        unsafe { hook.update(self.bytes.as_mut_ptr().cast()) };
        (LOADS.get(), SELECTED.take())
    }
}

#[test]
fn the_game_loads_the_character_once_and_again_for_each_request() {
    let mut menu = Menu::new();
    assert_eq!(menu.frame(true), (1, vec![BUTTONS[0]]));
    assert_eq!(menu.frame(true), (0, vec![]));
    REQUESTED.set(true);
    assert_eq!(menu.frame(true), (1, vec![BUTTONS[0]]));
    assert_eq!(menu.frame(true), (0, vec![]));
}

#[test]
fn a_load_the_game_puts_off_comes_at_a_later_frame() {
    let mut menu = Menu::new();
    menu.frame(false);
    REQUESTED.set(true);
    PUT_OFF.set(true);
    assert_eq!(menu.frame(false).0, 0);
    PUT_OFF.set(false);
    assert_eq!(menu.frame(false).0, 1);
}

#[test]
fn without_the_gender_toggle_the_character_is_still_read_again() {
    let mut menu = Menu::new();
    assert_eq!(menu.frame(false), (1, vec![]));
    REQUESTED.set(true);
    assert_eq!(menu.frame(false), (1, vec![]));
}

#[test]
fn a_tripped_kill_switch_leaves_the_menu_to_the_game() {
    let mut menu = Menu::new();
    TRIPPED.set(true);
    assert_eq!(menu.frame(true), (1, vec![]), "the game's own load");
    REQUESTED.set(true);
    assert_eq!(menu.frame(true), (0, vec![]));
}
