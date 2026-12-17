//! Mouse input on Retrofit's own buttons, read without MyGUI's event delegates.
//!
//! MyGUI raises a click by calling the widget's virtual `WidgetInput::onMouseButtonClick()`, which is empty in
//! WidgetInput and not overridden by Button, and only then fires the `eventMouseButtonClick` delegate. A watched button
//! therefore gets its own copy of its WidgetInput vtable, identical except that the click slot holds `record`; the main
//! menu's update picks the click up with `take` on the next frame. The wheel (`onMouseWheel(int)`, `take_wheel`),
//! drags and mouse moves (`take_drag`, see `drag`) are caught the same way, since those slots are empty too.
//!
//! Button does override `onMouseSetFocus` and `onMouseLostFocus` to highlight itself. Their slots hold recorders that
//! first call Button's functions, which the copy keeps after its regular slots; `focused` reports the watched widget
//! under the mouse. The game's own buttons keep the game's vtable.
//!
//! Building real delegates is not an option: a MyGUI 3.4.2 delegate holds a `std::function` and its list is a
//! `std::list`, so making one would mean reproducing the game's MSVC STL layout and allocating on its heap.

mod drag;

use std::ffi::c_void;
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use crate::game::build::{
    CLICK_SLOT, DRAG_SLOT, INPUT_SLOTS, LOST_FOCUS_SLOT, MOVE_SLOT, SET_FOCUS_SLOT, WHEEL_SLOT,
    WIDGET_INPUT_OFFSET,
};
pub use drag::Drag;
use drag::Pointer;

/// `ret 0`, the whole body of WidgetInput's empty click, wheel, drag and move handlers, which Button does not override
/// (see `build::mods_menu`). A slot starting with anything else has real behaviour and is never replaced.
const EMPTY_BODY: [u8; 3] = [0xc2, 0x00, 0x00];
/// Entries in a copy: the RTTI locator that precedes the first slot, the slots, then the original focus handlers
/// that the focus recorders call.
const ENTRIES: usize = INPUT_SLOTS + 1 + KEPT.len();
/// The slots whose original functions a copy keeps after its slots, in this order.
const KEPT: [usize; 2] = [LOST_FOCUS_SLOT, SET_FOCUS_SLOT];

/// One copy per original vtable. They are leaked, since a watched widget points at its copy for the rest of its life.
static COPIES: Mutex<Vec<VtableCopy>> = Mutex::new(Vec::new());
/// The last watched widget clicked, or 0.
static LAST: AtomicUsize = AtomicUsize::new(0);
/// The watched widget the wheel last turned over, or 0, and the rotation since the last `take_wheel` in MyGUI's units
/// (120 per notch, positive up).
static WHEELED: AtomicUsize = AtomicUsize::new(0);
static TURNED: AtomicI32 = AtomicI32::new(0);
/// The watched widget under the mouse, or 0.
static FOCUSED: AtomicUsize = AtomicUsize::new(0);
/// Mouse state over the watched widgets, including the drag since the last `take_drag`.
static POINTER: Mutex<Pointer> = Mutex::new(Pointer::NONE);
/// MyGUI's `MouseButton::Left`.
const LEFT_BUTTON: i32 = 0;

struct VtableCopy {
    original: usize,
    entries: &'static [usize; ENTRIES],
}

impl VtableCopy {
    /// The address of the first slot, which is what a widget's vtable pointer holds.
    fn slots(&self) -> usize {
        self.entries.as_ptr() as usize + size_of::<usize>()
    }
}

/// Starts recording mouse input on `widget` for `take` and the other readers.
///
/// Fails, leaving the widget untouched, if one of the replaced slots is not WidgetInput's empty handler.
///
/// # Safety
/// `widget` is a live Retrofit Button created during this frame. Call on the main thread.
pub unsafe fn watch(widget: *mut c_void) -> Result<(), String> {
    // A new widget can take a destroyed one's address; it is not under the mouse just because the old one was.
    let _ = FOCUSED.compare_exchange(widget as usize, 0, Ordering::Relaxed, Ordering::Relaxed);
    // SAFETY: the caller guarantees a live Button, which holds its WidgetInput vtable pointer at this offset.
    let cell = unsafe { widget.byte_add(WIDGET_INPUT_OFFSET).cast::<usize>() };
    // SAFETY: as above.
    let current = unsafe { cell.read() };
    // No code panics while holding the lock, so even a poisoned lock guards complete copies.
    let mut copies = COPIES.lock().unwrap_or_else(PoisonError::into_inner);
    if copies.iter().any(|copy| copy.slots() == current) {
        return Ok(());
    }
    let slots = match copies.iter().find(|copy| copy.original == current) {
        Some(copy) => copy.slots(),
        None => {
            // SAFETY: a live widget's vtable, with its RTTI locator before it and `INPUT_SLOTS` slots.
            let copy = unsafe { copy_of(current) }?;
            let slots = copy.slots();
            copies.push(copy);
            slots
        }
    };
    // SAFETY: the caller's contract; the copy is leaked, so it outlives the widget.
    unsafe { cell.write(slots) };
    Ok(())
}

/// Returns the watched widget clicked since the last call, if any.
pub fn take() -> Option<*mut c_void> {
    let widget = LAST.swap(0, Ordering::Relaxed);
    (widget != 0).then_some(widget as *mut c_void)
}

/// Returns the watched widget under the mouse, if any.
pub fn focused() -> Option<*mut c_void> {
    let widget = FOCUSED.load(Ordering::Relaxed);
    (widget != 0).then_some(widget as *mut c_void)
}

/// Returns the watched widget the wheel last turned over and the rotation since the last call, or `None` if the wheel
/// has not moved.
pub fn take_wheel() -> Option<(*mut c_void, i32)> {
    let turned = TURNED.swap(0, Ordering::Relaxed);
    let widget = WHEELED.swap(0, Ordering::Relaxed);
    (turned != 0 && widget != 0).then_some((widget as *mut c_void, turned))
}

/// Returns the last drag on a watched widget since the last call. A click without movement counts as a drag too.
pub fn take_drag() -> Option<Drag> {
    pointer(Pointer::take)
}

/// Runs `act` on the locked pointer state. `act` must not panic, which keeps a poisoned lock usable.
fn pointer<T>(act: impl FnOnce(&mut Pointer) -> T) -> T {
    act(&mut POINTER.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Makes a leaked copy of the WidgetInput vtable at `original` with the click, wheel, drag, move and focus slots
/// pointing at the recorders below. The focus recorders still call the functions they replace.
///
/// # Safety
/// `original` is a WidgetInput vtable, preceded by its RTTI locator and `INPUT_SLOTS` slots long.
unsafe fn copy_of(original: usize) -> Result<VtableCopy, String> {
    let table = original as *const usize;
    for (slot, what) in [
        (CLICK_SLOT, "click"),
        (WHEEL_SLOT, "wheel"),
        (DRAG_SLOT, "drag"),
        (MOVE_SLOT, "move"),
    ] {
        // SAFETY: the caller's contract.
        let function = unsafe { table.add(slot).read() };
        // SAFETY: a vtable slot points at a function, and its first bytes are readable code.
        let body = unsafe { (function as *const [u8; 3]).read_unaligned() };
        if body != EMPTY_BODY {
            return Err(format!(
                "the button's {what} slot holds {function:#x}, which starts {body:02x?}, not WidgetInput's empty one"
            ));
        }
    }
    let mut entries = [0usize; ENTRIES];
    for (index, entry) in entries.iter_mut().take(1 + INPUT_SLOTS).enumerate() {
        // SAFETY: the caller's contract: the locator at index -1, followed by the slots.
        *entry = unsafe { table.sub(1).add(index).read() };
    }
    for (kept, slot) in KEPT.into_iter().enumerate() {
        entries[1 + INPUT_SLOTS + kept] = entries[1 + slot];
    }
    entries[1 + CLICK_SLOT] = record as *const () as usize;
    entries[1 + WHEEL_SLOT] = record_wheel as *const () as usize;
    entries[1 + DRAG_SLOT] = record_drag as *const () as usize;
    entries[1 + MOVE_SLOT] = record_move as *const () as usize;
    entries[1 + LOST_FOCUS_SLOT] = record_lost_focus as *const () as usize;
    entries[1 + SET_FOCUS_SLOT] = record_set_focus as *const () as usize;
    Ok(VtableCopy {
        original,
        entries: Box::leak(Box::new(entries)),
    })
}

/// Replaces `onMouseButtonClick()`. MyGUI passes the WidgetInput base, not the widget.
extern "C" fn record(input: *mut c_void) {
    let widget = (input as usize).wrapping_sub(WIDGET_INPUT_OFFSET);
    LAST.store(widget, Ordering::Relaxed);
    pointer(|pointer| pointer.clicked(widget));
}

/// Replaces `onMouseDrag(int, int, MouseButton)`; the coordinates are the mouse position in the view.
extern "C" fn record_drag(input: *mut c_void, _left: i32, top: i32, button: i32) {
    if button == LEFT_BUTTON {
        let widget = (input as usize).wrapping_sub(WIDGET_INPUT_OFFSET);
        pointer(|pointer| pointer.dragged(widget, top));
    }
}

/// Replaces `onMouseMove(int, int)`; the coordinates are the mouse position in the view.
extern "C" fn record_move(input: *mut c_void, _left: i32, top: i32) {
    let widget = (input as usize).wrapping_sub(WIDGET_INPUT_OFFSET);
    pointer(|pointer| pointer.moved(widget, top));
}

/// Replaces `onMouseWheel(int)`.
extern "C" fn record_wheel(input: *mut c_void, turn: i32) {
    WHEELED.store(
        (input as usize).wrapping_sub(WIDGET_INPUT_OFFSET),
        Ordering::Relaxed,
    );
    let _ = TURNED.fetch_add(turn, Ordering::Relaxed);
}

/// Replaces `onMouseLostFocus(Widget*)`: runs Button's handler, then clears the widget as the one under the mouse.
extern "C-unwind" fn record_lost_focus(input: *mut c_void, new: *mut c_void) {
    // SAFETY: MyGUI only calls this through a watched widget's copy, which keeps the original handler after its slots.
    unsafe { kept(input, 0)(input, new) };
    let widget = (input as usize).wrapping_sub(WIDGET_INPUT_OFFSET);
    let _ = FOCUSED.compare_exchange(widget, 0, Ordering::Relaxed, Ordering::Relaxed);
    pointer(|pointer| pointer.left(widget));
}

/// Replaces `onMouseSetFocus(Widget*)`: runs Button's handler, then records the widget as the one under the mouse.
extern "C-unwind" fn record_set_focus(input: *mut c_void, old: *mut c_void) {
    // SAFETY: as above.
    unsafe { kept(input, 1)(input, old) };
    FOCUSED.store(
        (input as usize).wrapping_sub(WIDGET_INPUT_OFFSET),
        Ordering::Relaxed,
    );
}

/// Button's `onMouseSetFocus` and `onMouseLostFocus`, which may throw.
type FocusFn = extern "C-unwind" fn(*mut c_void, *mut c_void);

/// Returns the original function kept for the `KEPT[index]` slot of a watched widget's copy.
///
/// # Safety
/// `input` is the WidgetInput base of a widget that points at one of the copies.
unsafe fn kept(input: *mut c_void, index: usize) -> FocusFn {
    // SAFETY: the caller's contract: the base's first word points at the copy's slots, and the kept functions follow
    // them.
    unsafe {
        let slots = input.cast::<*const usize>().read();
        let function = slots.add(INPUT_SLOTS + index).read();
        std::mem::transmute::<usize, FocusFn>(function)
    }
}

#[cfg(test)]
mod tests;
