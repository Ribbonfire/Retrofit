use super::*;

/// Bodies for fake vtable slots: WidgetInput's empty handler and one with code of its own. Only read, never called.
static EMPTY: [u8; 3] = EMPTY_BODY;
static OWN: [u8; 3] = [0x48, 0x8b, 0xc4];

/// Calls to the fake Button's focus handlers: the WidgetInput base, the widget passed along, and whether focus was set.
static LIGHTS: Mutex<Vec<(usize, usize, bool)>> = Mutex::new(Vec::new());

extern "C" fn fake_lost_focus(input: *mut c_void, new: *mut c_void) {
    LIGHTS
        .lock()
        .expect("the lights")
        .push((input as usize, new as usize, false));
}

extern "C" fn fake_set_focus(input: *mut c_void, old: *mut c_void) {
    LIGHTS
        .lock()
        .expect("the lights")
        .push((input as usize, old as usize, true));
}

/// A fake vtable: a locator and slots holding distinct dummy values, except that the click, wheel, drag and move
/// slots point at handler bodies and the focus slots at the fake Button's functions.
///
/// Leaked, like the game's vtables: the process-wide copies are looked up by the original's address, and a freed
/// vtable's address could be reused by another test's.
fn vtable(click: &'static [u8; 3]) -> &'static [usize; ENTRIES] {
    vtable_with(click, &EMPTY)
}

fn vtable_with(click: &'static [u8; 3], wheel: &'static [u8; 3]) -> &'static [usize; ENTRIES] {
    let mut entries = [0usize; ENTRIES];
    for (index, entry) in entries.iter_mut().enumerate() {
        *entry = 0x1000 + index;
    }
    entries[1 + CLICK_SLOT] = click.as_ptr() as usize;
    entries[1 + WHEEL_SLOT] = wheel.as_ptr() as usize;
    entries[1 + DRAG_SLOT] = EMPTY.as_ptr() as usize;
    entries[1 + MOVE_SLOT] = EMPTY.as_ptr() as usize;
    entries[1 + LOST_FOCUS_SLOT] = fake_lost_focus as *const () as usize;
    entries[1 + SET_FOCUS_SLOT] = fake_set_focus as *const () as usize;
    Box::leak(Box::new(entries))
}

/// A fake widget whose WidgetInput base points at `vtable`'s slots.
fn widget(vtable: &[usize; ENTRIES]) -> Box<[usize; WIDGET_INPUT_OFFSET / 8 + 1]> {
    let mut widget = Box::new([0usize; WIDGET_INPUT_OFFSET / 8 + 1]);
    widget[WIDGET_INPUT_OFFSET / 8] = vtable.as_ptr() as usize + 8;
    widget
}

fn input_vtable(widget: &[usize]) -> *const usize {
    widget[WIDGET_INPUT_OFFSET / 8] as *const usize
}

#[test]
fn a_watched_buttons_copy_keeps_every_entry_but_the_recorded_ones_and_keeps_the_focus_functions_past_its_slots()
 {
    let original = vtable(&EMPTY);
    let mut button = widget(original);
    // SAFETY: a fake widget with the layout `watch` reads.
    unsafe { watch(button.as_mut_ptr().cast()) }.expect("an empty click slot");
    let slots = input_vtable(&button[..]);
    assert_ne!(slots, original.as_ptr().wrapping_add(1));
    for (index, &kept) in original.iter().take(1 + INPUT_SLOTS).enumerate() {
        // SAFETY: within the copy's entries, which start with the locator at index -1.
        let entry = unsafe { slots.sub(1).add(index).read() };
        let expected = match index.checked_sub(1) {
            Some(CLICK_SLOT) => record as *const () as usize,
            Some(WHEEL_SLOT) => record_wheel as *const () as usize,
            Some(DRAG_SLOT) => record_drag as *const () as usize,
            Some(MOVE_SLOT) => record_move as *const () as usize,
            Some(LOST_FOCUS_SLOT) => record_lost_focus as *const () as usize,
            Some(SET_FOCUS_SLOT) => record_set_focus as *const () as usize,
            _ => kept,
        };
        assert_eq!(entry, expected, "entry {index}");
    }
    // SAFETY: as above; the kept functions follow the slots.
    let past = unsafe {
        [
            slots.add(INPUT_SLOTS).read(),
            slots.add(INPUT_SLOTS + 1).read(),
        ]
    };
    assert_eq!(
        past,
        [original[1 + LOST_FOCUS_SLOT], original[1 + SET_FOCUS_SLOT]]
    );
}

#[test]
fn the_mouse_coming_onto_a_watched_button_and_leaving_it_lights_it_as_button_does_and_is_followed()
{
    // `FOCUSED` and `LIGHTS` are process-wide. The drag test also calls the lost-focus recorder, but only on its own
    // widget and with a Button handler that records nothing.
    let original = vtable(&EMPTY);
    let (mut button, mut other) = (widget(original), widget(original));
    let (address, other_address) = (
        button.as_mut_ptr().cast::<c_void>(),
        other.as_mut_ptr().cast::<c_void>(),
    );
    // SAFETY: as above.
    unsafe {
        watch(address).expect("an empty click slot");
        watch(other_address).expect("an empty click slot");
    }
    // SAFETY: the copy's focus slots, called with the WidgetInput base and a widget, as MyGUI calls them.
    let call = |widget: *mut c_void, slot: usize, passed: usize| unsafe {
        let input = widget.byte_add(WIDGET_INPUT_OFFSET);
        let function = input.cast::<*const usize>().read().add(slot).read();
        std::mem::transmute::<usize, extern "C" fn(*mut c_void, *mut c_void)>(function)(
            input,
            passed as *mut c_void,
        );
    };
    let input = address as usize + WIDGET_INPUT_OFFSET;
    assert_eq!(focused(), None);
    call(address, SET_FOCUS_SLOT, 7);
    assert_eq!(focused(), Some(address));
    call(other_address, LOST_FOCUS_SLOT, 8);
    assert_eq!(
        focused(),
        Some(address),
        "another widget's leaving changes nothing"
    );
    call(address, LOST_FOCUS_SLOT, 9);
    assert_eq!(focused(), None);
    let lights = std::mem::take(&mut *LIGHTS.lock().expect("the lights"));
    assert_eq!(
        lights,
        [
            (input, 7, true),
            (other_address as usize + WIDGET_INPUT_OFFSET, 8, false),
            (input, 9, false)
        ],
        "Button's own, with what MyGUI passed"
    );
}

#[test]
fn a_click_through_the_copy_is_taken_once_as_its_widget() {
    // The only test that calls the click recorder; the last click is process-wide.
    let original = vtable(&EMPTY);
    let mut button = widget(original);
    let address = button.as_mut_ptr().cast::<c_void>();
    // SAFETY: as above.
    unsafe { watch(address) }.expect("an empty click slot");
    // SAFETY: the copy's click slot holds `record`, called with the WidgetInput base as MyGUI calls it.
    unsafe {
        let click = input_vtable(&button[..]).add(CLICK_SLOT).read();
        let click = std::mem::transmute::<usize, extern "C" fn(*mut c_void)>(click);
        click(address.byte_add(WIDGET_INPUT_OFFSET));
    }
    assert_eq!(take(), Some(address));
    assert_eq!(take(), None);
}

#[test]
fn buttons_of_one_class_share_one_copy_and_a_second_watch_changes_nothing() {
    let original = vtable(&EMPTY);
    let (mut first, mut second) = (widget(original), widget(original));
    // SAFETY: as above.
    unsafe {
        watch(first.as_mut_ptr().cast()).expect("an empty click slot");
        watch(second.as_mut_ptr().cast()).expect("an empty click slot");
    }
    let copy = input_vtable(&first[..]);
    assert_eq!(input_vtable(&second[..]), copy);
    // SAFETY: as above.
    unsafe { watch(first.as_mut_ptr().cast()) }.expect("watched already");
    assert_eq!(input_vtable(&first[..]), copy);
    let original_slots = original.as_ptr() as usize + 8;
    let copies = COPIES.lock().unwrap_or_else(PoisonError::into_inner);
    assert_eq!(
        copies
            .iter()
            .filter(|copy| copy.original == original_slots)
            .count(),
        1
    );
}

#[test]
fn a_click_slot_with_a_body_of_its_own_is_refused_and_left_alone() {
    let original = vtable(&OWN);
    let mut button = widget(original);
    let before = input_vtable(&button[..]);
    // SAFETY: as above.
    let refused = unsafe { watch(button.as_mut_ptr().cast()) }.expect_err("a slot with a body");
    assert!(
        refused.ends_with("which starts [48, 8b, c4], not WidgetInput's empty one"),
        "{refused}"
    );
    assert_eq!(input_vtable(&button[..]), before);
}

#[test]
fn the_wheel_through_the_copy_is_taken_once_as_its_turns_summed_and_the_widget_it_last_turned_on() {
    // The only test that calls the wheel recorder; the accumulated rotation is process-wide.
    let original = vtable(&EMPTY);
    let (mut first, mut second) = (widget(original), widget(original));
    let (first, second) = (
        first.as_mut_ptr().cast::<c_void>(),
        second.as_mut_ptr().cast::<c_void>(),
    );
    // SAFETY: as above.
    unsafe {
        watch(first).expect("empty slots");
        watch(second).expect("empty slots");
    }
    assert_eq!(take_wheel(), None);
    // SAFETY: the copy's wheel slot holds `record_wheel`, called with the WidgetInput base as MyGUI calls it.
    unsafe {
        let wheel = first
            .byte_add(WIDGET_INPUT_OFFSET)
            .cast::<*const usize>()
            .read()
            .add(WHEEL_SLOT)
            .read();
        let wheel = std::mem::transmute::<usize, extern "C" fn(*mut c_void, i32)>(wheel);
        wheel(first.byte_add(WIDGET_INPUT_OFFSET), -120);
        wheel(first.byte_add(WIDGET_INPUT_OFFSET), -120);
        wheel(second.byte_add(WIDGET_INPUT_OFFSET), 120);
        wheel(second.byte_add(WIDGET_INPUT_OFFSET), -240);
    }
    assert_eq!(take_wheel(), Some((second, -360)));
    assert_eq!(take_wheel(), None);
}

#[test]
fn a_wheel_slot_with_a_body_of_its_own_is_refused_and_left_alone() {
    let original = vtable_with(&EMPTY, &OWN);
    let mut button = widget(original);
    let before = input_vtable(&button[..]);
    // SAFETY: as above.
    let refused = unsafe { watch(button.as_mut_ptr().cast()) }.expect_err("a slot with a body");
    assert!(
        refused.starts_with("the button's wheel slot holds"),
        "{refused}"
    );
    assert_eq!(input_vtable(&button[..]), before);
}

#[test]
fn the_mouses_moves_and_the_left_buttons_drag_through_the_copy_are_taken_as_a_drag_down_the_view() {
    // The pointer state is process-wide: a click or a focus loss in another test can end this drag, but never move
    // its positions.
    extern "C" fn quiet(_: *mut c_void, _: *mut c_void) {}
    let mut entries = *vtable(&EMPTY);
    // The fake Button's handler would push to `LIGHTS`, which another test checks.
    entries[1 + LOST_FOCUS_SLOT] = quiet as *const () as usize;
    let original = Box::leak(Box::new(entries));
    let mut button = widget(original);
    let address = button.as_mut_ptr().cast::<c_void>();
    // SAFETY: as above.
    unsafe { watch(address) }.expect("empty slots");
    let slot = |slot: usize| {
        // SAFETY: the copy's slots.
        unsafe { input_vtable(&button[..]).add(slot).read() }
    };
    // SAFETY: the copy's slots, which hold `record_move`, `record_drag` and `record_lost_focus`.
    let (moves, drags, leaves) = unsafe {
        (
            std::mem::transmute::<usize, extern "C" fn(*mut c_void, i32, i32)>(slot(MOVE_SLOT)),
            std::mem::transmute::<usize, extern "C" fn(*mut c_void, i32, i32, i32)>(slot(
                DRAG_SLOT,
            )),
            std::mem::transmute::<usize, extern "C" fn(*mut c_void, *mut c_void)>(slot(
                LOST_FOCUS_SLOT,
            )),
        )
    };
    // SAFETY: inside the fake widget.
    let input = unsafe { address.byte_add(WIDGET_INPUT_OFFSET) };
    let _ = take_drag();
    moves(input, 7, 100);
    drags(input, 8, 130, 1);
    assert_eq!(take_drag(), None, "the right button's");
    drags(input, 8, 130, LEFT_BUTTON);
    let drag = take_drag().expect("a drag");
    assert_eq!((drag.widget, drag.from, drag.to), (address, 100, 130));
    leaves(input, std::ptr::null_mut());
    drags(input, 8, 50, LEFT_BUTTON);
    let next = take_drag().expect("another drag");
    assert_eq!((next.from, next.to), (50, 50), "the old place is forgotten");
}
