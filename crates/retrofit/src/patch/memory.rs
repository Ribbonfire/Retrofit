//! Makes pages writable for the duration of a write.

use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::sync::{Mutex, PoisonError};

use windows_sys::Win32::System::Memory::{
    MEMORY_BASIC_INFORMATION, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
    PAGE_EXECUTE_WRITECOPY, PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualProtect, VirtualQuery,
};

const ANY_EXECUTE: PAGE_PROTECTION_FLAGS =
    PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;

/// Runs `write` while the pages under `[address, address + len)` are writable, then restores their old protection.
/// Executable pages stay executable throughout, so other code on them keeps running. The range must lie in one
/// region of uniform protection, since a single old protection is restored over all of it. A failed restore is not
/// reported: the write has happened, and the page stays usable.
///
/// Calls are serialized. Two concurrent calls on one page would each read the protection the other had set, and the
/// first to restore would leave the other writing to a read-only page. Startup patches from one thread, but the
/// trigger-contact lever rewrites a global callback pointer from whichever game thread runs physics init, and tests
/// patch from several threads.
///
/// # Safety
/// The range is mapped and stays mapped.
pub unsafe fn with_writable<R>(
    address: *const c_void,
    len: usize,
    write: impl FnOnce() -> R,
) -> io::Result<R> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let region = region(address)?;
    let region_end = (region.BaseAddress as usize).saturating_add(region.RegionSize);
    if (address as usize).saturating_add(len) > region_end {
        return Err(io::Error::other(
            "the range crosses pages with different protections",
        ));
    }
    let writable = if region.Protect & ANY_EXECUTE == 0 {
        PAGE_READWRITE
    } else {
        PAGE_EXECUTE_READWRITE
    };
    let mut old: PAGE_PROTECTION_FLAGS = 0;
    // SAFETY: the caller guarantees the range is mapped; `old` receives the previous protection.
    if unsafe { VirtualProtect(address, len, writable, &mut old) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let result = write();
    let mut ignored: PAGE_PROTECTION_FLAGS = 0;
    // SAFETY: the same range, restored to the protection VirtualProtect reported for it.
    unsafe { VirtualProtect(address, len, old, &mut ignored) };
    Ok(result)
}

/// Returns the region of pages with uniform state and protection that contains `address`, mapped or not.
pub(super) fn region(address: *const c_void) -> io::Result<MEMORY_BASIC_INFORMATION> {
    let mut info = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: VirtualQuery only describes the address, mapped or free, into `info`, whose size is passed with it.
    let written =
        unsafe { VirtualQuery(address, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) };
    if written == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(info)
    }
}

#[cfg(test)]
mod tests {
    use std::ptr;

    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READONLY, VirtualAlloc, VirtualFree,
    };

    use super::*;

    const PAGE: usize = 0x1000;

    /// Two committed pages, the first with `first`'s protection and the second with `second`'s.
    struct Pages(*mut u8);

    impl Pages {
        fn new(first: PAGE_PROTECTION_FLAGS, second: PAGE_PROTECTION_FLAGS) -> Self {
            // SAFETY: a fresh allocation, protected page by page below.
            let base = unsafe {
                VirtualAlloc(
                    ptr::null(),
                    2 * PAGE,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_READWRITE,
                )
            }
            .cast::<u8>();
            assert!(!base.is_null(), "{}", io::Error::last_os_error());
            let mut old = 0;
            // SAFETY: both pages belong to the allocation above.
            unsafe {
                assert_ne!(VirtualProtect(base.cast(), PAGE, first, &mut old), 0);
                assert_ne!(
                    VirtualProtect(base.add(PAGE).cast(), PAGE, second, &mut old),
                    0
                );
            }
            Self(base)
        }

        fn protection(&self, offset: usize) -> PAGE_PROTECTION_FLAGS {
            region(self.0.wrapping_add(offset).cast())
                .expect("the page is mapped")
                .Protect
        }
    }

    impl Drop for Pages {
        fn drop(&mut self) {
            // SAFETY: the allocation from `new`, released once.
            unsafe { VirtualFree(self.0.cast(), 0, MEM_RELEASE) };
        }
    }

    #[test]
    fn a_read_only_page_takes_the_write_and_is_read_only_again() {
        let pages = Pages::new(PAGE_READONLY, PAGE_READONLY);
        let cell = pages.0.cast::<u64>();
        // SAFETY: the cell is in the first page, written only while it is writable.
        let during = unsafe {
            with_writable(cell.cast(), 8, || {
                cell.write(7);
                pages.protection(0)
            })
        }
        .expect("the page is mapped");
        assert_eq!(during, PAGE_READWRITE);
        // SAFETY: the page is readable.
        assert_eq!(unsafe { cell.read() }, 7);
        assert_eq!(pages.protection(0), PAGE_READONLY);
    }

    #[test]
    fn an_executable_page_keeps_its_execute_right() {
        let pages = Pages::new(PAGE_EXECUTE_READ, PAGE_EXECUTE_READ);
        let cell = pages.0.cast::<u64>();
        // SAFETY: as above; nothing runs from these pages.
        let during = unsafe {
            with_writable(cell.cast(), 8, || {
                cell.write(7);
                pages.protection(0)
            })
        }
        .expect("the page is mapped");
        assert_eq!(during, PAGE_EXECUTE_READWRITE);
        assert_eq!(pages.protection(0), PAGE_EXECUTE_READ);
    }

    // Without serialized calls, the second thread would read the first one's writable protection as the old one, and
    // the first thread's restore would leave the second writing to a read-only page.
    #[test]
    fn writes_on_one_page_from_two_threads_each_find_it_writable() {
        let pages = Pages::new(PAGE_EXECUTE_READ, PAGE_EXECUTE_READ);
        let base = pages.0 as usize;
        std::thread::scope(|scope| {
            for thread in 0..2_usize {
                scope.spawn(move || {
                    let cell = (base + 8 * thread) as *mut u64;
                    for round in 0..20_000 {
                        // SAFETY: each thread's own cell in the first page, written only inside the call.
                        unsafe { with_writable(cell.cast(), 8, || cell.write(round)) }
                            .expect("the page is mapped");
                    }
                });
            }
        });
        assert_eq!(pages.protection(0), PAGE_EXECUTE_READ);
    }

    #[test]
    fn a_range_across_different_protections_is_refused() {
        let pages = Pages::new(PAGE_READONLY, PAGE_EXECUTE_READ);
        // SAFETY: both pages are mapped; the write is refused before it runs.
        let refused = unsafe { with_writable(pages.0.add(PAGE - 4).cast(), 8, || ()) };
        assert!(refused.is_err());
        assert_eq!(pages.protection(0), PAGE_READONLY);
        assert_eq!(pages.protection(PAGE), PAGE_EXECUTE_READ);
    }
}
