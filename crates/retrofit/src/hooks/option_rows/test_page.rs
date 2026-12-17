//! A stand-in options page for the row tests, with fakes of the game functions a row is added with.

use std::ffi::c_void;
use std::ptr;

use super::{Page, SharedPtr};

/// What a fake page function was called with.
#[derive(Debug, PartialEq, Eq)]
pub enum PageCall {
    StackAdd(usize),
    Alloc(usize),
    Maker(usize),
    Push(usize),
    Release(usize),
}

/// A test's event log, which records the page's calls alongside its own events.
pub trait Record {
    fn page(call: PageCall);
}

pub const SLOT: usize = 0x5107;
pub const CONTROL: usize = 0xc0de;
const ROWS_OFFSET: usize = 0x140;
pub const SLOT_STACK_OFFSET: usize = 0x30;

pub fn fake_page<R: Record>() -> Page {
    Page {
        push: push::<R>,
        stack_add: stack_add::<R>,
        alloc: alloc::<R>,
        release: release::<R>,
        rows_offset: ROWS_OFFSET,
        slot_stack_offset: SLOT_STACK_OFFSET,
    }
}

/// The page's memory and the address of its rows.
pub fn page_memory() -> (Box<[u8; 0x200]>, *mut c_void) {
    let mut page = Box::new([0u8; 0x200]);
    let rows = page.as_mut_ptr().wrapping_add(ROWS_OFFSET).cast();
    (page, rows)
}

unsafe extern "C" fn stack_add<R: Record>(stack: *mut c_void) -> *mut c_void {
    R::page(PageCall::StackAdd(stack as usize));
    SLOT as *mut c_void
}

pub unsafe extern "C" fn no_slot<R: Record>(stack: *mut c_void) -> *mut c_void {
    R::page(PageCall::StackAdd(stack as usize));
    ptr::null_mut()
}

pub unsafe extern "C" fn alloc<R: Record>(size: usize) -> *mut c_void {
    R::page(PageCall::Alloc(size));
    let words = vec![0xcccc_cccc_cccc_cccc_u64; size / 8];
    Box::leak(words.into_boxed_slice()).as_mut_ptr().cast()
}

pub unsafe extern "C" fn no_memory<R: Record>(size: usize) -> *mut c_void {
    R::page(PageCall::Alloc(size));
    ptr::null_mut()
}

pub unsafe extern "C" fn maker<R: Record>(
    shared: *mut SharedPtr,
    row: *mut c_void,
) -> *mut SharedPtr {
    R::page(PageCall::Maker(row as usize));
    // SAFETY: the shared pointer `Page::own` passes.
    unsafe {
        shared.write(SharedPtr {
            object: row,
            control: CONTROL as *mut c_void,
        });
    }
    shared
}

unsafe extern "C" fn push<R: Record>(_rows: *mut c_void, shared: *const SharedPtr) {
    // SAFETY: the shared pointer the caller passes.
    R::page(PageCall::Push(unsafe { (*shared).object } as usize));
}

unsafe extern "C" fn release<R: Record>(shared: *mut SharedPtr) {
    // SAFETY: the shared pointer `Page::own` passes.
    R::page(PageCall::Release(unsafe { (*shared).control } as usize));
}
