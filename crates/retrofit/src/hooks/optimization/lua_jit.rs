//! Turns on LuaJIT's compiler for the game's Lua. The game ships LuaJIT but never opens the `jit` library, so the
//! compiler stays off; it creates every Lua state through its `luaL_newstate` import. The detour opens the library on
//! each new state, which turns the compiler on, and then checks with LuaJIT that it is on.

use std::ffi::{CStr, c_void};
use std::fmt;
use std::ptr;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

use crate::game::image::Image;
use crate::game::lua::{self, LuaApi, LuaState, NewStateFn};
use crate::module::Pinned;
use crate::patch::slot::{self, SwapError};
use crate::speed_up;
use crate::stats::{self, Counter};

const NEW_STATE: &str = "luaL_newstate";
const STATUS_CHUNK: &CStr = c"return jit.status()";

// Set once, before the import slot points at the detour.
static API: OnceLock<LuaApi> = OnceLock::new();
// Set by the first panic, or by the kill switch. From then on the detour returns the game's states untouched, as it
// does while the player has the speed-ups off (`speed_up`).
static OFF: AtomicBool = AtomicBool::new(false);

/// Leaves every Lua state created from now on as the game makes it (used by the kill switch); states created before
/// keep their JIT.
pub fn turn_off() {
    OFF.store(true, Ordering::Relaxed);
}

#[derive(Debug)]
pub enum InstallError {
    ExeNotPe,
    NoLuaDll,
    MissingExport(&'static CStr),
    NoImport,
    AlreadyInstalled,
    /// The slot already points elsewhere, usually at another mod that turns the JIT on itself (SM-EnableJIT).
    Redirected(usize),
    Swap(SwapError),
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ExeNotPe => f.write_str("the exe's headers could not be read"),
            Self::NoLuaDll => write!(f, "{} is not loaded", lua::DLL_NAME),
            Self::MissingExport(name) => write!(
                f,
                "{} has no export {}",
                lua::DLL_NAME,
                name.to_string_lossy()
            ),
            Self::NoImport => write!(
                f,
                "the exe does not import {NEW_STATE} from {} by name",
                lua::DLL_NAME
            ),
            Self::AlreadyInstalled => f.write_str("the hook is already installed"),
            Self::Redirected(found) => write!(
                f,
                "the exe's {NEW_STATE} import already points at {found:#x}"
            ),
            Self::Swap(error) => error.fmt(f),
        }
    }
}

/// Where the hook was installed: the RVA of the exe's `luaL_newstate` import slot.
pub struct Installed {
    pub slot_rva: u32,
}

/// Points the exe's `luaL_newstate` import at the detour, which `_pinned` keeps loaded for good. Runs in DllMain,
/// before the game creates any Lua state.
pub fn install(_pinned: &Pinned) -> Result<Installed, InstallError> {
    // SAFETY: a null name asks for the exe, which outlives every DLL in the process.
    let exe = unsafe { GetModuleHandleW(ptr::null()) };
    // SAFETY: the exe's base address; the exe stays loaded.
    let image = unsafe { Image::loaded(exe.cast_const().cast()) }.ok_or(InstallError::ExeNotPe)?;
    // SAFETY: the name is a NUL-terminated wide string; no module is loaded by this call.
    let lua_dll = unsafe { GetModuleHandleW(lua::DLL_NAME_W) };
    if lua_dll.is_null() {
        return Err(InstallError::NoLuaDll);
    }
    let api = LuaApi::resolve(lua_dll).map_err(InstallError::MissingExport)?;
    let slot_rva = image
        .import_slot(lua::DLL_NAME, NEW_STATE)
        .ok_or(InstallError::NoImport)?;
    let slot = image.address(slot_rva).ok_or(InstallError::NoImport)?;
    API.set(api).map_err(|_| InstallError::AlreadyInstalled)?;
    // Typed as the API's own luaL_newstate, so the compiler checks the detour's signature against it.
    let detour: NewStateFn = new_state_detour;
    // SAFETY: an import slot inside the exe's image, which stays mapped. The swap succeeds only while the slot
    // holds lua51.dll's luaL_newstate, and the detour has that function's signature.
    unsafe {
        slot::swap(
            slot.cast_mut().cast(),
            api.new_state as usize,
            detour as usize,
        )
    }
    .map_err(|error| match error {
        SwapError::Foreign(found) => InstallError::Redirected(found),
        other => InstallError::Swap(other),
    })?;
    Ok(Installed { slot_rva })
}

extern "C" fn new_state_detour() -> *mut LuaState {
    let api = API
        .get()
        .expect("the API is stored before the import slot points here");
    // SAFETY: the game's own luaL_newstate, called as the game would have called it.
    let state = unsafe { (api.new_state)() };
    if state.is_null() {
        return state;
    }
    let outcome = if OFF.load(Ordering::Relaxed) || speed_up::paused() {
        Outcome::SkippedWhileOff
    } else {
        // SAFETY: the state was created just now on this thread, and the game has not seen it yet.
        let outcome = unsafe { enable_jit(api, state) };
        if outcome == Outcome::Panicked {
            OFF.store(true, Ordering::Relaxed);
        }
        outcome
    };
    counter(outcome).bump();
    state
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    JitOn,
    OpenFailed,
    StatusFailed,
    StatusOff,
    Panicked,
    SkippedWhileOff,
}

fn counter(outcome: Outcome) -> &'static Counter {
    let counters = &stats::LUA_JIT;
    match outcome {
        Outcome::JitOn => &counters.jit_on,
        Outcome::OpenFailed => &counters.open_failed,
        Outcome::StatusFailed => &counters.status_failed,
        Outcome::StatusOff => &counters.status_off,
        Outcome::Panicked => &counters.panicked,
        Outcome::SkippedWhileOff => &counters.skipped_while_off,
    }
}

// Turns LuaJIT's compiler on in `state`, restoring the stack afterwards even after a panic.
//
// # Safety
// `state` is a live state of the lua51.dll `api` came from, and no other thread uses it during the call.
unsafe fn enable_jit(api: &LuaApi, state: *mut LuaState) -> Outcome {
    // SAFETY: the caller's contract.
    let top = unsafe { (api.get_top)(state) };
    // A panic can only come from Rust code between two Lua calls, so the state is still consistent afterwards.
    // SAFETY: the caller's contract.
    let outcome =
        std::panic::catch_unwind(|| unsafe { open_jit(api, state) }).unwrap_or(Outcome::Panicked);
    // SAFETY: `top` was the stack's height on entry; lowering back to it drops only what this call pushed.
    unsafe { (api.set_top)(state, top) };
    outcome
}

// Opens the `jit` library and asks LuaJIT whether its compiler is on. Both steps run protected, so a Lua error
// never unwinds through Rust. Leaves what it pushed on the stack.
//
// # Safety
// As for `enable_jit`.
unsafe fn open_jit(api: &LuaApi, state: *mut LuaState) -> Outcome {
    // SAFETY: `luaopen_jit` is a lua_CFunction; lua_cpcall calls it protected and keeps none of its results.
    let opened = unsafe { (api.cpcall)(state, api.open_jit, ptr::null_mut::<c_void>()) } == 0;
    if opened {
        // SAFETY: the caller's contract.
        unsafe { jit_status(api, state) }
    } else {
        Outcome::OpenFailed
    }
}

// Runs `jit.status()` in `state` and reads its first result. Leaves what it pushed on the stack.
//
// # Safety
// As for `enable_jit`.
unsafe fn jit_status(api: &LuaApi, state: *mut LuaState) -> Outcome {
    // SAFETY: the caller's contract; the chunk is NUL-terminated, and loading it is protected inside LuaJIT.
    let loaded = unsafe { (api.load_string)(state, STATUS_CHUNK.as_ptr()) } == 0;
    // SAFETY: the loaded chunk is on top of the stack, with no arguments; one result is kept.
    if !loaded || unsafe { (api.pcall)(state, 0, 1, 0) } != 0 {
        return Outcome::StatusFailed;
    }
    // SAFETY: the call's one result is on top of the stack.
    if unsafe { (api.to_boolean)(state, -1) } != 0 {
        Outcome::JitOn
    } else {
        Outcome::StatusOff
    }
}

#[cfg(test)]
mod tests;
