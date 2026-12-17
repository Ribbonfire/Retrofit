//! What turns a game row into one of Retrofit's: a copy of its class's vtable with our refresh, and our callable in the
//! row's `std::function`. The row classes Retrofit builds on (`OptionsItemOnOff`, `OptionsItemDropDown`) have two
//! virtual functions, the destructor and refresh; the page calls refresh on every row before it shows.

use std::ffi::c_void;

use crate::game::build::CallbackOffsets;
use crate::game::image::Image;
use crate::game::rtti;
use crate::hooks::InstallError;
use crate::hooks::msvc::{Callback, CallbackVtable, EmptyFunction, MsvcString};

/// A row class's virtual functions: its destructor, then refresh.
const VTABLE_SLOTS: usize = 2;
const REFRESH_SLOT: usize = 1;

/// `OptionsItemDropDown`'s constructor, `constructor(row, slot, &label, &key, &function)`. Declared "C", so a C++
/// exception it throws ends the process instead of unwinding through Rust frames.
pub(crate) type DropdownConstructFn = unsafe extern "C" fn(
    *mut c_void,
    *mut c_void,
    *const MsvcString,
    *const MsvcString,
    *const EmptyFunction,
) -> *mut c_void;

/// A row's refresh, `refresh(row)`, which the page calls through the row's vtable.
pub(crate) type RefreshFn = unsafe extern "C" fn(*mut c_void);

/// A row's copy of its class's vtable, with the complete object locator in front of the first slot as MSVC lays it
/// out, so RTTI still names the class.
#[repr(C)]
pub(crate) struct RowVtable {
    pub(crate) locator: usize,
    pub(crate) slots: [usize; VTABLE_SLOTS],
}

/// Returns a copy of the row class's vtable at `vtable` with `refresh` swapped in, leaked so it lives for the rest of
/// the process, and the class's `type_info`. A class with more virtual functions than a row class has is refused.
pub(crate) fn vtable_copy(
    image: &Image,
    vtable: u32,
    refresh: RefreshFn,
) -> Result<(&'static RowVtable, usize), InstallError> {
    let slot = |index: usize| {
        rtti::slot_rva(vtable, index as u32)
            .and_then(|rva| image.read_at::<u64>(rva))
            .map(|address| address as usize)
            .ok_or(InstallError::OutsideImage)
    };
    let mut slots = [0; VTABLE_SLOTS];
    for (index, copied) in slots.iter_mut().enumerate() {
        *copied = slot(index)?;
    }
    // If the class had a virtual function past the copied slots, the game would call through whatever follows the copy.
    let text = image.section(".text").ok_or(InstallError::OutsideImage)?;
    let after = slot(VTABLE_SLOTS)?;
    if image
        .rva_of(after as u64)
        .is_some_and(|rva| text.contains(rva, 1))
    {
        return Err(InstallError::Shape(
            "the class has more virtual functions than its copy",
        ));
    }
    let (locator, descriptor) =
        rtti::locator_and_type(image, vtable).ok_or(InstallError::OutsideImage)?;
    let type_info = image.place(descriptor).ok_or(InstallError::OutsideImage)?;
    slots[REFRESH_SLOT] = refresh as usize;
    let copy = Box::leak(Box::new(RowVtable {
        locator: locator as usize,
        slots,
    }));
    Ok((copy, type_info))
}

/// Whether a row of `size` has a `std::function` at `callback` that can hold our callable, suitably aligned.
pub(crate) const fn holds_our_callable(callback: CallbackOffsets, size: usize) -> bool {
    let aligned = callback.storage.is_multiple_of(align_of::<Callback<u8>>())
        && callback.pointer.is_multiple_of(align_of::<*mut c_void>());
    let fits = size_of::<Callback<u8>>() <= callback.pointer
        && callback.storage + callback.pointer + size_of::<usize>() <= size;
    aligned && fits
}

/// Makes the constructed `row` ours: puts our callable in its `std::function` at `callback`, which the constructor left
/// empty, and points it at `vtable`.
///
/// # Safety
/// `row` is a constructed row of `vtable`'s class, whose function at `callback` (`holds_our_callable`) is empty.
pub(crate) unsafe fn adopt<V>(
    row: *mut c_void,
    callback: CallbackOffsets,
    callable: &'static CallbackVtable<V>,
    vtable: &'static RowVtable,
) {
    // SAFETY: by the caller's contract the function's storage and impl pointer lie inside the row, aligned, and the
    // vptr is at its start.
    unsafe {
        let storage = row.byte_add(callback.storage);
        storage.cast::<Callback<V>>().write(Callback {
            vtable: callable,
            row,
        });
        storage
            .byte_add(callback.pointer)
            .cast::<*mut c_void>()
            .write(storage);
        row.cast::<*const usize>().write(vtable.slots.as_ptr());
    }
}

#[cfg(test)]
mod tests;
