//! Queries about the modules loaded in the process, and pinning Retrofit's own module so it is never unloaded from
//! under its hooks.

use std::ffi::{CStr, c_void};
use std::io;
use std::mem::size_of;
use std::path::PathBuf;
use std::ptr;

use retrofit_update::layout;
use windows_sys::Win32::Foundation::{GetLastError, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN,
    GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleHandleExW, GetProcAddress,
    LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};

/// Returns the file of the module whose image contains `address`, if any.
pub fn containing(address: usize) -> Option<PathBuf> {
    let mut module: HMODULE = ptr::null_mut();
    // SAFETY: with FROM_ADDRESS the "name" is only an address to look up; UNCHANGED_REFCOUNT takes no
    // reference, and the handle is used at once.
    let found = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            address as *const u16,
            &mut module,
        )
    };
    if found == 0 {
        None
    } else {
        layout::module_file(module)
    }
}

/// Loads the Windows DLL `name` from System32 on first use and keeps it for the life of the process, so the core's
/// static imports stay limited to modules the game loads anyway. The game's folder is never searched. A module of
/// this name already in the process is used as it is (a mod loader's proxy forwards to the real one); anyone who can
/// write to the game's folder is outside the threat model.
pub fn system_dll(name: &str) -> Result<HMODULE, String> {
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: a NUL-terminated name, searched for in System32 only.
    let module =
        unsafe { LoadLibraryExW(wide.as_ptr(), ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if module.is_null() {
        // SAFETY: reads this thread's last error, set by the failed load.
        let error = unsafe { GetLastError() };
        return Err(format!("{name} did not load (error {error})"));
    }
    Ok(module)
}

/// Returns the export `name` of `module` as a function pointer of type `F`.
///
/// # Safety
/// `F` is an `unsafe extern "C" fn` type matching the export's real signature.
pub unsafe fn export<F: Copy>(module: HMODULE, name: &'static CStr) -> Result<F, &'static CStr> {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    // SAFETY: `name` is NUL-terminated; GetProcAddress only reads the module's export table.
    let function = unsafe { GetProcAddress(module, name.as_ptr().cast()) }.ok_or(name)?;
    // SAFETY: both are plain function pointers of the same size, and the caller vouches for `F`'s signature.
    Ok(unsafe { std::mem::transmute_copy::<unsafe extern "system" fn() -> isize, F>(&function) })
}

/// Proof that Retrofit's module stays loaded until the process exits. Anything that leaves the process pointing at
/// Retrofit's code for good (an exception handler, a hook) takes one, so it cannot be installed before the pin.
pub struct Pinned {
    base: usize,
}

impl Pinned {
    /// The base address of Retrofit's image.
    pub fn base(&self) -> usize {
        self.base
    }
}

/// Pins Retrofit's own module so it stays loaded until the process exits, whatever `FreeLibrary` calls follow. Its
/// hooks are never removed, so its code must never go away.
pub fn pin_self() -> io::Result<Pinned> {
    let inside: fn() -> io::Result<Pinned> = pin_self;
    let mut pinned: HMODULE = ptr::null_mut();
    // SAFETY: with FROM_ADDRESS the "name" is an address inside the module; the handle is the module's base.
    let done = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
            (inside as *const c_void).cast::<u16>(),
            &mut pinned,
        )
    };
    if done == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(Pinned {
            base: pinned as usize,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exe_path_and_the_module_holding_a_function_agree() {
        let exe = layout::module_file(ptr::null_mut()).expect("the test binary has a path");
        let function: fn() = the_exe_path_and_the_module_holding_a_function_agree;
        let here = containing(function as usize);
        assert_eq!(here.as_deref(), Some(exe.as_path()));
    }

    #[test]
    fn no_module_holds_address_zero() {
        assert_eq!(containing(0), None);
    }

    #[test]
    fn the_module_holding_this_code_is_pinned_at_its_base() {
        // In a test the module is the test binary, which the process never unloads anyway.
        let function: fn() = the_module_holding_this_code_is_pinned_at_its_base;
        let pinned = pin_self().expect("pinned");
        let mut module: HMODULE = ptr::null_mut();
        // SAFETY: as in `containing`.
        let found = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                    | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                function as *const u16,
                &mut module,
            )
        };
        assert_ne!(found, 0);
        assert_eq!(pinned.base(), module as usize);
    }
}
