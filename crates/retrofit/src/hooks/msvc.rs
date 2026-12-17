//! MSVC standard library layouts (x64, as the game's STL builds them) that Retrofit passes to the game or reads back:
//! `std::string`, the callable inside an option row's `std::function`, and a `std::function<void()>` that calls Rust.

use std::ffi::{CStr, c_void};

/// The longest text MSVC stores inside the string itself (small string optimization); longer text is on the heap.
const INLINE_CAPACITY: usize = 15;

/// `std::basic_string<char>`: 16 bytes of inline text or a pointer to it, then the size and the capacity.
#[repr(C)]
pub struct MsvcString {
    text: [u8; INLINE_CAPACITY + 1],
    size: usize,
    capacity: usize,
}

impl MsvcString {
    /// Builds a string that borrows `text`, which must outlive every read of it. It is meant for the game to copy,
    /// never to free or grow. MSVC strings are NUL-terminated, as a `CStr` is.
    pub fn over(text: &CStr) -> Self {
        let size = text.count_bytes();
        let mut string = Self {
            text: [0; INLINE_CAPACITY + 1],
            size,
            capacity: INLINE_CAPACITY,
        };
        if size <= INLINE_CAPACITY {
            string.text[..=size].copy_from_slice(text.to_bytes_with_nul());
        } else {
            string.text[..8].copy_from_slice(&(text.as_ptr() as u64).to_le_bytes());
            string.capacity = size;
        }
        string
    }

    /// The string's text, without the NUL.
    ///
    /// # Safety
    /// The string was built by `over` from text that is still alive, or is a live string of the game's, so that
    /// heap text really has `size` bytes behind the pointer.
    pub unsafe fn bytes(&self) -> &[u8] {
        if self.capacity > INLINE_CAPACITY {
            let pointer =
                u64::from_le_bytes(self.text[..8].try_into().expect("8 bytes")) as *const u8;
            // SAFETY: the caller's contract.
            unsafe { std::slice::from_raw_parts(pointer, self.size) }
        } else {
            // MSVC never builds an inline string longer than the buffer; read nothing from such a one.
            self.text.get(..self.size).unwrap_or_default()
        }
    }

    /// Overwrites the string's heap text with `text` in place. Returns false, writing nothing, when the text is inline
    /// or `text` does not fit the capacity.
    ///
    /// # Safety
    /// The string is a live one of the game's, so its pointer has room for `capacity` bytes and a NUL. Nothing else
    /// reads or writes it meanwhile.
    pub unsafe fn rewrite(&mut self, text: &[u8]) -> bool {
        if self.capacity <= INLINE_CAPACITY || text.len() > self.capacity {
            return false;
        }
        let pointer = u64::from_le_bytes(self.text[..8].try_into().expect("8 bytes")) as *mut u8;
        // SAFETY: the caller's contract; `text` and its NUL fit the capacity, and `text` is our own memory.
        unsafe {
            pointer.copy_from_nonoverlapping(text.as_ptr(), text.len());
            pointer.add(text.len()).write(0);
        }
        self.size = text.len();
        true
    }
}

/// The virtual functions of `std::_Func_base<void, std::string, V>`, in vtable order. This is an option row's
/// function: its click handler calls it with the row's key and the clicked value (`bool` for an On/Off row,
/// `MyGUI::Any` for a dropdown), each passed by pointer to a temporary of the caller's.
#[repr(C)]
pub struct CallbackVtable<V: 'static> {
    pub copy: unsafe extern "C" fn(*const Callback<V>, *mut c_void) -> *mut Callback<V>,
    pub move_to: unsafe extern "C" fn(*mut Callback<V>, *mut c_void) -> *mut Callback<V>,
    pub call: unsafe extern "C" fn(*mut Callback<V>, *mut MsvcString, *mut V),
    pub target_type: unsafe extern "C" fn(*const Callback<V>) -> *const c_void,
    pub delete_this: unsafe extern "C" fn(*mut Callback<V>, bool),
    pub get: unsafe extern "C" fn(*const Callback<V>) -> *const c_void,
}

/// The callable held by a row's `std::function`, carrying a pointer to its row. It is small enough for MSVC to keep in
/// the function's own storage, so it is never allocated or freed.
#[repr(C)]
pub struct Callback<V: 'static> {
    pub vtable: &'static CallbackVtable<V>,
    pub row: *mut c_void,
}

impl<V> Clone for Callback<V> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<V> Copy for Callback<V> {}

impl<V> Callback<V> {
    /// `_Copy(where)`: copies the callable to `where`, the storage of another `std::function` of the same size.
    ///
    /// # Safety
    /// `callback` is a live callable; `to` is such a storage, pointer-aligned.
    pub unsafe extern "C" fn place(callback: *const Self, to: *mut c_void) -> *mut Self {
        let to = to.cast::<Self>();
        // SAFETY: the caller's contract; a callable is two pointers, well inside the 7-qword storage.
        unsafe { to.write(*callback) };
        to
    }

    /// `_Move(where)`: the callable owns nothing, so a move is a copy.
    ///
    /// # Safety
    /// As for `place`.
    pub unsafe extern "C" fn place_moved(callback: *mut Self, to: *mut c_void) -> *mut Self {
        // SAFETY: the caller's contract.
        unsafe { Self::place(callback, to) }
    }

    /// `_Delete_this(deallocate)`: nothing to free. The callable lives in the function's own storage, like MSVC's
    /// small callables, and the row's destructor passes `deallocate` as false for it.
    pub unsafe extern "C" fn keep(_callback: *mut Self, _deallocate: bool) {}

    /// `_Get()`: returns the callable itself.
    pub unsafe extern "C" fn get(callback: *const Self) -> *const c_void {
        callback.cast()
    }
}

/// An empty `std::function` of any signature: zeroed storage and a null impl. Passing one to a row's constructor leaves
/// the row's function empty, so Retrofit can write its own callable in afterwards.
#[repr(C)]
pub struct EmptyFunction {
    storage: [usize; FUNCTION_STORAGE_QWORDS],
    implementation: *const c_void,
}

impl EmptyFunction {
    pub const fn new() -> Self {
        Self {
            storage: [0; FUNCTION_STORAGE_QWORDS],
            implementation: std::ptr::null(),
        }
    }
}

/// A `std::function` is 7 qwords of storage followed by its impl pointer, as MSVC's STL lays it out on x64. The game's
/// main menu update builds one that way, and PopUpManager copies one through the pointer at `+0x38`.
const FUNCTION_STORAGE_QWORDS: usize = 7;

/// A `std::function<void()>` that calls a plain Rust function. It is for game functions that call whatever they are
/// given without checking (an empty one would throw `std::bad_function_call`). The callable sits in the function's own
/// storage, as MSVC keeps small ones, so nothing is allocated, and a copy made by the game is stored the same way.
#[repr(C)]
pub struct PlainFunction {
    storage: [usize; FUNCTION_STORAGE_QWORDS],
    implementation: *const Plain,
}

/// The virtual functions of `std::_Func_base<void>`, in vtable order.
#[repr(C)]
struct PlainVtable {
    copy: unsafe extern "C" fn(*const Plain, *mut c_void) -> *mut Plain,
    move_to: unsafe extern "C" fn(*mut Plain, *mut c_void) -> *mut Plain,
    call: unsafe extern "C-unwind" fn(*mut Plain),
    target_type: unsafe extern "C" fn(*const Plain) -> *const c_void,
    delete_this: unsafe extern "C" fn(*mut Plain, bool),
    get: unsafe extern "C" fn(*const Plain) -> *const c_void,
}

/// The callable: its vtable, then the function to call.
#[repr(C)]
#[derive(Clone, Copy)]
struct Plain {
    vtable: &'static PlainVtable,
    then: fn(),
}

static PLAIN_VTABLE: PlainVtable = PlainVtable {
    copy: place_plain,
    move_to: move_plain,
    call: call_plain,
    target_type: no_type,
    delete_this: keep_plain,
    get: get_plain,
};

impl PlainFunction {
    /// Runs `f` with a function that calls `then`. The function stays in place until `f` returns, since its impl
    /// pointer points into itself.
    pub fn with<R>(then: fn(), f: impl FnOnce(&Self) -> R) -> R {
        let mut function = Self {
            storage: [0; FUNCTION_STORAGE_QWORDS],
            implementation: std::ptr::null(),
        };
        let callable = function.storage.as_mut_ptr().cast::<Plain>();
        // SAFETY: the storage is 56 bytes, usize-aligned, and a Plain is two pointers.
        unsafe {
            callable.write(Plain {
                vtable: &PLAIN_VTABLE,
                then,
            });
        }
        function.implementation = callable;
        f(&function)
    }
}

// `_Copy(where)` and `_Move(where)`: copy the callable to `where`, the storage of another `std::function` of the same
// size.
unsafe extern "C" fn place_plain(plain: *const Plain, to: *mut c_void) -> *mut Plain {
    let to = to.cast::<Plain>();
    // SAFETY: `plain` is a live callable; `to` is a std::function's storage, 56 bytes aligned as a pointer.
    unsafe { to.write(plain.read()) };
    to
}

unsafe extern "C" fn move_plain(plain: *mut Plain, to: *mut c_void) -> *mut Plain {
    // SAFETY: as for `place_plain`; a Plain owns nothing, so a move is a copy.
    unsafe { place_plain(plain, to) }
}

// `_Do_call()`. `then` may call game functions that throw, so it is not wrapped in `catch_unwind`.
unsafe extern "C-unwind" fn call_plain(plain: *mut Plain) {
    // SAFETY: a live callable the game calls through its vtable.
    let then = unsafe { (*plain).then };
    then();
}

// `target_type()`: only `std::function::target_type` uses it, and the game never calls that on these.
unsafe extern "C" fn no_type(_plain: *const Plain) -> *const c_void {
    std::ptr::null()
}

// `_Delete_this(deallocate)`: nothing to free; every Plain lives in a function's own storage.
unsafe extern "C" fn keep_plain(_plain: *mut Plain, _deallocate: bool) {}

unsafe extern "C" fn get_plain(plain: *const Plain) -> *const c_void {
    plain.cast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_text_is_kept_inside_the_string_and_a_long_one_behind_its_pointer() {
        let short = MsvcString::over(c"On");
        assert_eq!((short.size, short.capacity), (2, 15));
        assert_eq!(short.text[..3], *b"On\0");
        // SAFETY: made by `over` from a static text.
        assert_eq!(unsafe { short.bytes() }, b"On");
        let fifteen = MsvcString::over(c"fifteen bytes!!");
        assert_eq!((fifteen.size, fifteen.capacity), (15, 15));
        assert_eq!(fifteen.text, *b"fifteen bytes!!\0");
        let text = c"Keep Advanced (Retrofit)";
        let long = MsvcString::over(text);
        assert_eq!((long.size, long.capacity), (24, 24));
        assert_eq!(long.text[..8], (text.as_ptr() as u64).to_le_bytes());
        // SAFETY: as above.
        assert_eq!(unsafe { long.bytes() }, text.to_bytes());
        let empty = MsvcString::over(c"");
        assert_eq!((empty.size, empty.capacity, empty.text[0]), (0, 15, 0));
    }

    #[test]
    fn the_layouts_are_msvcs() {
        assert_eq!(size_of::<MsvcString>(), 32);
        assert_eq!(size_of::<CallbackVtable<u8>>(), 6 * 8);
        assert_eq!(size_of::<Callback<u8>>(), 16);
        assert_eq!(size_of::<PlainFunction>(), 64);
        assert_eq!(std::mem::offset_of!(PlainFunction, implementation), 0x38);
        assert_eq!(size_of::<EmptyFunction>(), 64);
        assert_eq!(std::mem::offset_of!(EmptyFunction, implementation), 0x38);
        assert_eq!(size_of::<PlainVtable>(), 6 * 8);
        assert!(size_of::<Plain>() <= FUNCTION_STORAGE_QWORDS * 8);
    }

    static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    fn counted() {
        CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    // Mirrors the game: PopUpManager copies the function into its request's storage with `_Copy`, the OK button calls
    // the copy with `_Do_call`, and when the request ends it releases the copy with `_Delete_this(false)`, since the
    // copy is local to the request.
    #[test]
    fn a_plain_function_is_copied_called_and_dropped_as_msvc_does_it() {
        PlainFunction::with(counted, |function| {
            let storage = function.storage.as_ptr().cast::<Plain>();
            assert_eq!(function.implementation, storage);
            let mut request = [0usize; FUNCTION_STORAGE_QWORDS + 1];
            let into = request.as_mut_ptr().cast::<c_void>();
            // SAFETY: the impl pointer points at a live Plain; `request` is a function's storage and more.
            unsafe {
                let source = &*function.implementation;
                let copy = (source.vtable.copy)(function.implementation, into);
                assert_eq!(copy.cast::<c_void>(), into);
                assert!(std::ptr::eq((*copy).vtable, &PLAIN_VTABLE));
                assert_eq!(CALLS.load(std::sync::atomic::Ordering::Relaxed), 0);
                ((*copy).vtable.call)(copy);
                assert_eq!(CALLS.load(std::sync::atomic::Ordering::Relaxed), 1);
                assert_eq!(((*copy).vtable.get)(copy), copy.cast_const().cast());
                assert!(((*copy).vtable.target_type)(copy).is_null());
                ((*copy).vtable.delete_this)(copy, false);
                let mut moved = [0usize; FUNCTION_STORAGE_QWORDS];
                let to = moved.as_mut_ptr().cast::<c_void>();
                let moved_to = ((*copy).vtable.move_to)(copy, to);
                assert_eq!(moved_to.cast::<c_void>(), to);
                ((*moved_to).vtable.call)(moved_to);
                assert_eq!(CALLS.load(std::sync::atomic::Ordering::Relaxed), 2);
            }
            assert_eq!(request[2..], [0; FUNCTION_STORAGE_QWORDS - 1]);
        });
    }

    unsafe extern "C" fn never_called(_: *mut Callback<u8>, _: *mut MsvcString, _: *mut u8) {
        unreachable!("only placed, moved, dropped and got")
    }

    unsafe extern "C" fn no_target(_: *const Callback<u8>) -> *const c_void {
        std::ptr::null()
    }

    static ROW_VTABLE: CallbackVtable<u8> = CallbackVtable {
        copy: Callback::place,
        move_to: Callback::place_moved,
        call: never_called,
        target_type: no_target,
        delete_this: Callback::keep,
        get: Callback::get,
    };

    #[test]
    fn a_row_callable_copies_and_moves_as_itself_and_frees_nothing() {
        let mut callable = Callback {
            vtable: &ROW_VTABLE,
            row: 0x40 as *mut c_void,
        };
        let expected = [std::ptr::from_ref(&ROW_VTABLE) as usize, 0x40];
        for moved in [false, true] {
            let mut storage = [0usize; FUNCTION_STORAGE_QWORDS];
            let to = storage.as_mut_ptr().cast::<c_void>();
            // SAFETY: a storage of MSVC's size.
            let placed = unsafe {
                if moved {
                    (ROW_VTABLE.move_to)(&mut callable, to)
                } else {
                    (ROW_VTABLE.copy)(&callable, to)
                }
            };
            assert_eq!(placed as usize, to as usize);
            // SAFETY: the callable just placed.
            unsafe {
                (ROW_VTABLE.delete_this)(placed, false);
                assert_eq!((ROW_VTABLE.get)(placed), placed.cast_const().cast());
            }
            assert_eq!(storage[..2], expected);
            assert_eq!(storage[2..], [0; 5]);
        }
    }

    #[test]
    fn an_empty_function_has_no_impl() {
        let empty = EmptyFunction::new();
        assert!(empty.implementation.is_null());
        assert_eq!(empty.storage, [0; FUNCTION_STORAGE_QWORDS]);
    }
}
