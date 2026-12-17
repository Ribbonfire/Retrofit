//! SM RTX, a path tracer that ships as a `dxgi.dll` beside the game's exe (Workshop 3810075045). Two features talk to
//! it: the outfit passes it the skins' folders, and the world editor asks it to show the game's own picture.

mod symbols;

use std::path::{Path, PathBuf};

use retrofit_update::disk;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

use crate::game::image::Image;

pub use self::symbols::{SymbolsError, function_rva};

const DLL_NAME: &str = "dxgi.dll";

/// Whether SM RTX's `dxgi.dll` is loaded in the process.
pub enum Dll {
    Absent,
    /// Loaded, but its PE headers could not be read.
    NoHeaders,
    Loaded(Image),
}

/// Finds SM RTX's `dxgi.dll` beside `exe` among the loaded modules. The exe imports it, so it stays loaded. The lookup
/// goes by full path because System32's `dxgi.dll` has the same name and SM RTX loads that one too.
pub fn loaded(exe: &Path) -> Dll {
    let Some(folder) = exe.parent() else {
        return Dll::Absent;
    };
    let dll = disk::wide(&folder.join(DLL_NAME));
    // SAFETY: a NUL-terminated path; the call only looks the module up and takes no reference.
    let base = unsafe { GetModuleHandleW(dll.as_ptr()) };
    if base.is_null() {
        return Dll::Absent;
    }
    // SAFETY: the base of a loaded module, which stays loaded (the exe imports it).
    unsafe { Image::loaded(base.cast()) }.map_or(Dll::NoHeaders, Dll::Loaded)
}

/// The path of SM RTX's symbol table, which it ships beside its runtime for its own crash reports.
pub fn symbols_file(exe_folder: &Path) -> PathBuf {
    exe_folder
        .join("SM-RTX")
        .join("Deployment")
        .join("dxgi.symbols")
}
