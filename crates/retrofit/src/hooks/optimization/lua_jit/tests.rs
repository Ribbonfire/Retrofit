//! These run against the game's own lua51.dll, which is not part of this repository: set `RETROFIT_LUA51` to its path
//! and run `cargo test -p retrofit hooks::optimization::lua_jit:: -- --ignored`.

use std::os::windows::ffi::OsStrExt;

use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;

use super::*;

#[test]
#[ignore = "needs the game's lua51.dll: RETROFIT_LUA51=<path> cargo test -p retrofit hooks::optimization::lua_jit:: -- --ignored"]
fn the_games_lua_gets_its_compiler_on_and_keeps_its_stack() {
    let path =
        std::env::var_os("RETROFIT_LUA51").expect("RETROFIT_LUA51 names the game's lua51.dll");
    let wide: Vec<u16> = path.encode_wide().chain([0]).collect();
    // SAFETY: a NUL-terminated path. lua51.dll's dependencies (kernel32, the VC runtime) load from the system.
    let module = unsafe { LoadLibraryW(wide.as_ptr()) };
    assert!(!module.is_null(), "{}", std::io::Error::last_os_error());
    let api = LuaApi::resolve(module).expect("lua51.dll exports the API");
    // SAFETY: lua_close's C signature.
    let close: unsafe extern "C" fn(*mut LuaState) =
        unsafe { crate::module::export(module, c"lua_close") }
            .expect("lua51.dll exports lua_close");

    // SAFETY: a fresh state, used by this thread only until it is closed.
    unsafe {
        let state = (api.new_state)();
        assert!(!state.is_null());
        // The control: a state as the game creates it has no jit library, so the check cannot pass.
        assert_eq!(jit_status(&api, state), Outcome::StatusFailed);
        (api.set_top)(state, 0);

        assert_eq!(enable_jit(&api, state), Outcome::JitOn);
        assert_eq!((api.get_top)(state), 0);
        // Whatever the caller had on the stack stays there.
        assert_eq!((api.load_string)(state, c"return 1".as_ptr()), 0);
        assert_eq!(
            enable_jit(&api, state),
            Outcome::JitOn,
            "opening the library twice is harmless"
        );
        assert_eq!((api.get_top)(state), 1);
        close(state);
    }
    // SAFETY: loaded above; no state of it remains.
    unsafe { FreeLibrary(module) };
}
