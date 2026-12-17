//! A stand-in PopUpManager for the tests of what shows in the game's OK and YES/NO popups.

use std::ffi::c_void;
use std::mem;

use super::{GamePopup, OkFn, YesNoFn};
use crate::game::build::{OK_POPUP_SLOT, YES_NO_POPUP_SLOT};
use crate::hooks::msvc::PlainFunction;

/// Presses OK the way PopUpManager handles `on_ok` (its YES/NO popup treats the pressed button's function the same
/// way). It copies the function through its impl pointer at +0x38 with `_Copy` (slot 0) into its request; the button
/// later calls the copy's `_Do_call` (slot 2), and the request's end calls `_Delete_this(false)` (slot 4).
///
/// # Safety
/// `on_ok` is a live std::function<void()> as MSVC lays it out.
pub unsafe fn press_ok(on_ok: *const PlainFunction) {
    // SAFETY: the caller's contract, read as raw MSVC layouts.
    unsafe {
        let implementation = on_ok.cast::<usize>().add(7).read() as *const *const usize;
        assert!(!implementation.is_null(), "an empty std::function");
        let vtable = implementation.read();
        let copy: unsafe extern "C" fn(*const c_void, *mut c_void) -> *mut c_void =
            mem::transmute(vtable.read());
        let mut request = [0usize; 8];
        let copied = copy(implementation.cast(), request.as_mut_ptr().cast());

        let copied_vtable = copied.cast::<*const usize>().read();
        let call: unsafe extern "C" fn(*mut c_void) = mem::transmute(copied_vtable.add(2).read());
        call(copied);
        let delete: unsafe extern "C" fn(*mut c_void, bool) =
            mem::transmute(copied_vtable.add(4).read());
        delete(copied, false);
    }
}

/// A stand-in PopUpManager: a 15-slot vtable with the OK popup in slot 8, an object whose first qword is the vtable,
/// and the instance cell pointing at the object.
pub struct FakeGame {
    pub vtable: Box<[usize; 15]>,
    pub object: Box<[usize; 4]>,
    pub instance: Box<usize>,
}

impl FakeGame {
    pub fn with_ok(ok: OkFn) -> Self {
        let mut vtable = Box::new([0usize; 15]);
        vtable[OK_POPUP_SLOT as usize] = ok as usize;
        let object = Box::new([vtable.as_ptr() as usize, 0, 0, 0]);
        let instance = Box::new(object.as_ptr() as usize);
        Self {
            vtable,
            object,
            instance,
        }
    }

    /// The same game with the YES/NO popup in slot 9.
    pub fn with_yes_no(mut self, yes_no: YesNoFn) -> Self {
        self.vtable[YES_NO_POPUP_SLOT as usize] = yes_no as usize;
        self
    }

    pub fn popup(&self) -> GamePopup {
        GamePopup {
            instance: &raw const *self.instance as usize,
            manager_vtable: self.vtable.as_ptr() as usize,
            ok_popup: self.vtable[OK_POPUP_SLOT as usize],
            yes_no_popup: Some(self.vtable[YES_NO_POPUP_SLOT as usize]).filter(|&slot| slot != 0),
        }
    }
}
