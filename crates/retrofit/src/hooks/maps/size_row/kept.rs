//! State a window with the side row keeps between the game's calls: its boxes, what they held on the last frame, and
//! whether a refused Create needs the window shown again.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::{Boxes, NOTE_COLOUR, PAST_COLOUR, Row, Seen, Sides, Window, refusal_note};
use crate::{kill_switch, log};

pub struct Kept {
    window: Window,
    /// The row of the most recently made window, whose Create button reads it. The window lives as long as its
    /// editor, and Create's "unsaved changes" prompt is modal, so its widgets outlive every click that reads them.
    boxes: Mutex<Option<Boxes>>,
    seen: Mutex<Seen>,
    /// Set by a refused Create, for the editor's next frame to show the window again.
    show_again: AtomicBool,
}

impl Kept {
    pub const fn new(window: Window) -> Self {
        Self {
            window,
            boxes: Mutex::new(None),
            seen: Mutex::new(Seen {
                width: Vec::new(),
                height: Vec::new(),
            }),
            show_again: AtomicBool::new(false),
        }
    }

    pub fn boxes(&self) -> Option<Boxes> {
        *self.boxes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn keep(&self, boxes: Option<Boxes>) {
        *self.boxes.lock().unwrap_or_else(PoisonError::into_inner) = boxes;
    }

    fn seen(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Called for a window just made, up to its last button: adds the row below it, unless the kill switch tripped.
    ///
    /// # Safety
    /// As for `Row::add`.
    pub unsafe fn made(&self, row: &Row, rows: *mut u8) {
        self.keep(None);
        *self.seen() = Seen::made(self.window.limits);
        self.show_again.store(false, Ordering::Relaxed);
        if kill_switch::tripped() {
            return;
        }
        // SAFETY: the caller's contract.
        match unsafe { row.add(rows, &self.window) } {
            Ok(boxes) => self.keep(Some(boxes)),
            Err(why) => log::line(&format!(
                "{} gets no sides of your own, {why}; its own sizes stay",
                self.window.name
            )),
        }
    }

    /// Runs on each editor frame while the editor holds `window` (0 for none). Copies a side typed in one box to the
    /// other and, after a refused Create, runs `show_again` on the window: the click hides it once its call returns,
    /// so this frame is the first chance to show it. Boxes of any other window are dropped, since their widgets may
    /// have gone with their editor.
    ///
    /// # Safety
    /// On the main thread, outside a click; `window` is live or 0.
    pub unsafe fn frame(&self, row: &Row, window: usize, show_again: impl FnOnce(*const u8)) {
        let Some(boxes) = self.boxes() else {
            return;
        };
        if window != boxes.window {
            self.keep(None);
            return;
        }
        if self.show_again.swap(false, Ordering::Relaxed) {
            show_again(window as *const u8);
        }
        // SAFETY: the caller's contract; these are the boxes of the editor's live window.
        unsafe { row.mirror(boxes, &mut self.seen()) };
    }

    /// Create's click: returns the sides its boxes hold. If they are refused, the note explains why and the window is
    /// shown again on the next frame; otherwise the note goes back to the limits.
    ///
    /// # Safety
    /// On the main thread, inside the click of the most recently made window, which hides it without destroying it.
    pub unsafe fn create(&self, row: &Row) -> Sides {
        let boxes = self.boxes();
        let limits = self.window.limits;
        // SAFETY: the caller's contract.
        let sides = boxes.map_or(Sides::both(limits.default_side()), |boxes| unsafe {
            row.sides(boxes, limits, &mut self.seen())
        });
        let refusal = sides.refusal();
        self.show_again.store(refusal.is_some(), Ordering::Relaxed);
        if let Some(boxes) = boxes {
            // SAFETY: as above.
            unsafe {
                match refusal {
                    Some(refusal) => row.say(boxes, &refusal_note(refusal, limits), &PAST_COLOUR),
                    None => row.say(boxes, self.window.note, &NOTE_COLOUR),
                }
            };
        }
        sides
    }
}

/// The widget the window object holds at offset `at`.
///
/// # Safety
/// `window` is a live window object with a widget's pointer there.
pub unsafe fn widget_at(window: *const u8, at: usize) -> *mut c_void {
    // SAFETY: the caller's contract.
    unsafe { window.add(at).cast::<*mut c_void>().read() }
}
