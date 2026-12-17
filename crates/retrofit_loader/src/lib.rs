//! The loader, `DLLModules\retrofit.dll`.
//!
//! SM-DLL-Injector loads it from its own `DllMain` at process attach. Within that same attach the loader picks the core
//! version `Retrofit\slots.txt` names, verifies it, loads it and starts it, so the core comes up as early as Retrofit
//! did when it was a single DLL.

mod start;

use std::ffi::c_void;

use retrofit_update::build_mark;
use windows_sys::Win32::Foundation::HINSTANCE;
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows_sys::core::BOOL;

/// This build's mark ([`build_mark`]), exported so xtask can read it from the file.
#[unsafe(no_mangle)]
pub static RETROFIT_BUILD: [u8; build_mark::BYTES] = build_mark::THIS;

/// Windows calls this under the loader lock. The start does only kernel32 work, loads one DLL by full path (the
/// injector's own pattern, one level deeper) and never waits for another thread.
#[unsafe(no_mangle)]
extern "system" fn DllMain(module: HINSTANCE, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        // A panic must not unwind into the Windows loader. It leaves nothing half done: the core is either started or
        // not.
        let _ = std::panic::catch_unwind(|| start::run(module));
    }
    1
}
