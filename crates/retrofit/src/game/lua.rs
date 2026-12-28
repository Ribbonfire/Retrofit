//! The lua51.dll (LuaJIT 2.1) entry points Retrofit calls, resolved by name from the module the game loaded.
//! Signatures follow LuaJIT's `lua.h` and `lauxlib.h`; x64 Windows has a single C calling convention.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::mem::offset_of;

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::core::PCWSTR;

use crate::module::export;

pub const DLL_NAME: &str = "lua51.dll";
/// `DLL_NAME` for the wide-string API; a test keeps the two equal.
pub const DLL_NAME_W: PCWSTR = windows_sys::w!("lua51.dll");

#[repr(C)]
pub struct LuaState {
    _opaque: [u8; 0],
}

pub type CFunction = unsafe extern "C" fn(*mut LuaState) -> c_int;
pub type NewStateFn = unsafe extern "C" fn() -> *mut LuaState;

#[derive(Clone, Copy)]
pub struct LuaApi {
    pub new_state: NewStateFn,
    pub open_jit: CFunction,
    pub cpcall: unsafe extern "C" fn(*mut LuaState, CFunction, *mut c_void) -> c_int,
    pub load_string: unsafe extern "C" fn(*mut LuaState, *const c_char) -> c_int,
    pub pcall: unsafe extern "C" fn(*mut LuaState, c_int, c_int, c_int) -> c_int,
    pub to_boolean: unsafe extern "C" fn(*mut LuaState, c_int) -> c_int,
    pub get_top: unsafe extern "C" fn(*mut LuaState) -> c_int,
    pub set_top: unsafe extern "C" fn(*mut LuaState, c_int),
}

impl LuaApi {
    /// Every entry point from `module`; the error names the first one it does not export.
    pub fn resolve(module: HMODULE) -> Result<Self, &'static CStr> {
        // SAFETY: each field's type is that function's own C signature in LuaJIT 2.1's headers.
        unsafe {
            Ok(Self {
                new_state: export(module, c"luaL_newstate")?,
                open_jit: export(module, c"luaopen_jit")?,
                cpcall: export(module, c"lua_cpcall")?,
                load_string: export(module, c"luaL_loadstring")?,
                pcall: export(module, c"lua_pcall")?,
                to_boolean: export(module, c"lua_toboolean")?,
                get_top: export(module, c"lua_gettop")?,
                set_top: export(module, c"lua_settop")?,
            })
        }
    }
}

/// `lua_Debug`.
#[repr(C)]
pub struct LuaDebug {
    event: c_int,
    name: *const c_char,
    name_what: *const c_char,
    what: *const c_char,
    /// The name the function's source was loaded under, behind a mark.
    pub source: *const c_char,
    pub current_line: c_int,
    upvalues: c_int,
    line_defined: c_int,
    last_line_defined: c_int,
    short_source: [c_char; 60],
    call: c_int,
}

const _: () = {
    assert!(offset_of!(LuaDebug, source) == 0x20);
    assert!(offset_of!(LuaDebug, current_line) == 0x28);
    assert!(size_of::<LuaDebug>() == 0x78);
};

impl LuaDebug {
    pub fn new() -> Self {
        // SAFETY: numbers and pointers, for which zero is a value.
        unsafe { std::mem::zeroed() }
    }
}

/// What tells a C function which script line called it.
#[derive(Clone, Copy)]
pub struct CallerApi {
    pub get_stack: unsafe extern "C" fn(*mut LuaState, c_int, *mut LuaDebug) -> c_int,
    pub get_info: unsafe extern "C" fn(*mut LuaState, *const c_char, *mut LuaDebug) -> c_int,
}

impl CallerApi {
    /// Both entry points from `module`; the error names the first one it does not export.
    pub fn resolve(module: HMODULE) -> Result<Self, &'static CStr> {
        // SAFETY: each field's type is that function's own C signature in LuaJIT 2.1's headers.
        unsafe {
            Ok(Self {
                get_stack: export(module, c"lua_getstack")?,
                get_info: export(module, c"lua_getinfo")?,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wide_dll_name_is_the_dll_name() {
        let wide: Vec<u16> = (0..)
            // SAFETY: `w!` ends the string with a NUL, and the loop stops there.
            .map(|index| unsafe { *DLL_NAME_W.add(index) })
            .take_while(|&unit| unit != 0)
            .collect();
        assert_eq!(String::from_utf16_lossy(&wide), DLL_NAME);
    }
}
