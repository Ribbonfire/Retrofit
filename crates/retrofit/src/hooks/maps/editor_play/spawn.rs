//! Spawns the player under the editor's camera.
//!
//! A Creative game places a new player with three script calls (CreativeGame and CreativeBaseWorld):
//! `world:loadCell(0, 0, ...)`, then `sm.physics.spherecast` from (16, 16, 1024) to (16, 16, -1024), then
//! `sm.character.createCharacter(player, world, pos)` at the hit, 0.4 m up. Their bindings are wrapped here. Once
//! after each Play, the cell becomes the spot's, both ends of the cast move to the spot's x and y (we edit the
//! script's own Vec3s, so the hit it computes is under the spot), and the character gets the camera's heading. Each
//! call is matched on the script's exact arguments; any other call passes through untouched, and nothing is armed
//! outside a Play.

use std::f32::consts::FRAC_PI_2;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

use super::guarded;
use crate::game::build::editor_play::{CREATE_CHARACTER, LOAD_CELL, SPHERECAST};
use crate::game::build::{Bindings, CELL_METRES};
use crate::game::image::Image;
use crate::game::lua::{self, LuaState};
use crate::log;
use crate::module::export;
use crate::patch::slot::{self, SwapError};

/// Where the player spawns and which way they face: the camera's x and y clamped to the world, and its heading as a
/// character yaw (`atan2(y, x) - pi/2` of the view direction, as SurvivalGame converts a spawn node's direction).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub yaw: f32,
}

/// How far inside the world's edge the spot stays, in metres.
const EDGE_METRES: f32 = 2.0;
/// The script's own spawn spot and the heights its cast runs between.
const GAME_SPOT: [f32; 2] = [16.0, 16.0];
const CAST_FROM: f32 = 1024.0;
/// The height the script uses when its cast hits nothing: (16, 16, 100).
const MISSED_AT: f32 = 100.0;

impl Spot {
    /// The spot under a camera at `eye` looking at `target`, kept inside the world's `bounds` in cells (first x, one
    /// past the last x, first y, one past the last y). An empty world has no bounds and does not clamp.
    pub fn under_camera(eye: [f32; 3], target: [f32; 2], bounds: [i32; 4]) -> Self {
        let [least_x, past_x, least_y, past_y] = bounds;
        let inside = |at: f32, least: i32, past: i32| {
            if past > least {
                let metres = CELL_METRES as f32;
                at.clamp(
                    least as f32 * metres + EDGE_METRES,
                    past as f32 * metres - EDGE_METRES,
                )
            } else {
                at
            }
        };
        let (dx, dy) = (target[0] - eye[0], target[1] - eye[1]);
        let yaw = if dx.hypot(dy) > 0.01 {
            dy.atan2(dx) - FRAC_PI_2
        } else {
            0.0
        };
        Self {
            x: inside(eye[0], least_x, past_x),
            y: inside(eye[1], least_y, past_y),
            yaw,
        }
    }

    pub fn cell(&self) -> [f64; 2] {
        let metres = CELL_METRES as f32;
        [
            f64::from((self.x / metres).floor()),
            f64::from((self.y / metres).floor()),
        ]
    }
}

#[derive(Debug)]
pub enum InstallError {
    NoLuaDll,
    MissingExport(&'static CStr),
    /// A binding the table should hold is missing.
    NoBinding(&'static str),
    /// Two tables hold the same binding with different functions.
    TwoFunctions(&'static str),
    Swap(&'static str, SwapError),
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoLuaDll => write!(f, "{} is not loaded", lua::DLL_NAME),
            Self::MissingExport(name) => {
                write!(f, "{} exports no {}", lua::DLL_NAME, name.to_string_lossy())
            }
            Self::NoBinding(name) => write!(f, "its binding table holds no {name}"),
            Self::TwoFunctions(name) => write!(f, "its tables hold two functions for {name}"),
            Self::Swap(name, error) => write!(f, "{name}'s entry: {error}"),
        }
    }
}

/// The lua51.dll functions the wrappers use to read and change their arguments.
struct Lua {
    kind: unsafe extern "C" fn(*mut LuaState, c_int) -> c_int,
    to_number: unsafe extern "C" fn(*mut LuaState, c_int) -> f64,
    push_number: unsafe extern "C" fn(*mut LuaState, f64),
    replace: unsafe extern "C" fn(*mut LuaState, c_int),
    to_userdata: unsafe extern "C" fn(*mut LuaState, c_int) -> *mut c_void,
    get_metatable: unsafe extern "C" fn(*mut LuaState, c_int) -> c_int,
    get_field: unsafe extern "C" fn(*mut LuaState, c_int, *const c_char),
    raw_equal: unsafe extern "C" fn(*mut LuaState, c_int, c_int) -> c_int,
    set_top: unsafe extern "C" fn(*mut LuaState, c_int),
}

/// A binding, `lua_CFunction`. "C-unwind" so a Lua error raised by the game's function unwinds through the wrapper.
type BindingFn = unsafe extern "C-unwind" fn(*mut LuaState) -> c_int;

const LUA_TNUMBER: c_int = 3;
const LUA_TUSERDATA: c_int = 7;
const LUA_REGISTRYINDEX: c_int = -10000;
/// The registry name of the metatable on the game's Vec3 userdata; the userdata block is three f32.
const VEC3: &CStr = c"Vec3";

static LUA: OnceLock<Lua> = OnceLock::new();
static CREATE: AtomicUsize = AtomicUsize::new(0);
static LOAD: AtomicUsize = AtomicUsize::new(0);
static CAST: AtomicUsize = AtomicUsize::new(0);
/// Set once all three entries are swapped.
static INSTALLED: AtomicBool = AtomicBool::new(false);

/// The spot for the Play in progress, and which of its three calls are still pending.
static SPOT: Mutex<Option<Spot>> = Mutex::new(None);
static LOAD_ARMED: AtomicBool = AtomicBool::new(false);
static CAST_ARMED: AtomicBool = AtomicBool::new(false);
static CREATE_ARMED: AtomicBool = AtomicBool::new(false);

/// Swaps the three bindings' entries in `tables` (sm.character, the world's two tables, sm.physics) for the wrappers.
///
/// # Safety
/// The tables are the ones discovery found in the loaded exe, and the game's Lua has not registered them yet.
pub unsafe fn install(image: &Image, tables: &[Bindings; 4]) -> Result<(), InstallError> {
    // SAFETY: a NUL-terminated wide name; this call loads no module.
    let module = unsafe { GetModuleHandleW(lua::DLL_NAME_W) };
    if module.is_null() {
        return Err(InstallError::NoLuaDll);
    }
    // SAFETY: each field's type is that function's C signature in LuaJIT 2.1's lua.h.
    let api = unsafe {
        Lua {
            kind: export(module, c"lua_type").map_err(InstallError::MissingExport)?,
            to_number: export(module, c"lua_tonumber").map_err(InstallError::MissingExport)?,
            push_number: export(module, c"lua_pushnumber").map_err(InstallError::MissingExport)?,
            replace: export(module, c"lua_replace").map_err(InstallError::MissingExport)?,
            to_userdata: export(module, c"lua_touserdata").map_err(InstallError::MissingExport)?,
            get_metatable: export(module, c"lua_getmetatable")
                .map_err(InstallError::MissingExport)?,
            get_field: export(module, c"lua_getfield").map_err(InstallError::MissingExport)?,
            raw_equal: export(module, c"lua_rawequal").map_err(InstallError::MissingExport)?,
            set_top: export(module, c"lua_settop").map_err(InstallError::MissingExport)?,
        }
    };
    let _ = LUA.set(api);
    let [character, world, world_methods, physics] = tables;
    let wrapped: [(&Bindings, &'static str, &AtomicUsize, BindingFn); 4] = [
        (character, CREATE_CHARACTER, &CREATE, create_character),
        (world, LOAD_CELL, &LOAD, load_cell),
        (world_methods, LOAD_CELL, &LOAD, load_cell),
        (physics, SPHERECAST, &CAST, spherecast),
    ];
    // Find every entry first: the three wrappers go in together or not at all, since a cell moved without its cast
    // would put the player where nothing stands.
    let mut found = Vec::with_capacity(wrapped.len());
    for (table, name, original, wrapper) in wrapped {
        let (cell, game) =
            entry(image, table.table_rva, name).ok_or(InstallError::NoBinding(name))?;
        let differs =
            |&(_, kept, other, _, _): &(*mut usize, usize, &AtomicUsize, BindingFn, _)| {
                std::ptr::eq(other, original) && kept != game
            };
        if found.iter().any(differs) {
            return Err(InstallError::TwoFunctions(name));
        }
        let address = image.address(cell).ok_or(InstallError::NoBinding(name))? as *mut usize;
        found.push((address, game, original, wrapper, name));
    }
    for (address, game, original, wrapper, name) in found {
        original.store(game, Ordering::SeqCst);
        // SAFETY: the entry's function cell in the exe's .rdata, holding the binding's function; the wrapper is a
        // lua_CFunction that calls it.
        unsafe { slot::swap(address, game, wrapper as usize) }
            .map_err(|error| InstallError::Swap(name, error))?;
    }
    INSTALLED.store(true, Ordering::SeqCst);
    Ok(())
}

/// The RVA of the function cell of `name`'s entry in the table at `table_rva`, and the function's address.
pub fn entry(image: &Image, table_rva: u32, name: &str) -> Option<(u32, usize)> {
    let rdata = image.section(".rdata")?;
    // The game's tables hold a few dozen entries; past this the walk has left the table.
    const MOST_ENTRIES: u32 = 256;
    (0..MOST_ENTRIES)
        .map(|index| table_rva + index * 16)
        .map_while(|at| {
            let [name_at, function] = image.read_at::<[u64; 2]>(at)?;
            (name_at != 0).then_some((at, name_at, function))
        })
        .find(|&(_, name_at, _)| {
            image
                .rva_of(name_at)
                .is_some_and(|rva| image.has_name_in(rdata, rva, name))
        })
        .map(|(at, _, function)| (at + 8, function as usize))
}

/// Arms the three wrappers for the player of a Play, if all three are installed.
pub fn arm(spot: Spot) {
    if !INSTALLED.load(Ordering::SeqCst) {
        return;
    }
    *spot_slot() = Some(spot);
    for armed in [&LOAD_ARMED, &CAST_ARMED, &CREATE_ARMED] {
        armed.store(true, Ordering::SeqCst);
    }
}

/// Disarms everything once the game a Play started has ended.
pub fn disarm() {
    for armed in [&LOAD_ARMED, &CAST_ARMED, &CREATE_ARMED] {
        armed.store(false, Ordering::SeqCst);
    }
    *spot_slot() = None;
}

fn spot_slot() -> std::sync::MutexGuard<'static, Option<Spot>> {
    SPOT.lock().unwrap_or_else(PoisonError::into_inner)
}

fn armed_spot(armed: &AtomicBool) -> Option<Spot> {
    if !armed.load(Ordering::SeqCst) {
        return None;
    }
    *spot_slot()
}

// Claims the call for this binding: true once per Play, for the first matching call.
fn claim(armed: &AtomicBool) -> bool {
    armed.swap(false, Ordering::SeqCst)
}

/// Whether a coordinate the script computed from the spot equals the spot's, allowing for float error in its lerp.
fn at(value: f32, spot: f32) -> bool {
    (value - spot).abs() < 0.01
}

fn call_original(original: &AtomicUsize, state: *mut LuaState) -> c_int {
    // SAFETY: the binding's original function, stored before its entry was swapped for the wrapper that calls this.
    let game = unsafe { std::mem::transmute::<usize, BindingFn>(original.load(Ordering::SeqCst)) };
    // SAFETY: the Lua state the game called the binding with.
    unsafe { game(state) }
}

impl Lua {
    // The three f32 of the Vec3 at `index`, if the argument there is one.
    //
    // # Safety
    // `state` is the Lua state a binding was called with.
    unsafe fn vec3(&self, state: *mut LuaState, index: c_int) -> Option<*mut [f32; 3]> {
        // SAFETY: the caller's contract; each call leaves the stack as it found it.
        unsafe {
            if (self.kind)(state, index) != LUA_TUSERDATA || (self.get_metatable)(state, index) == 0
            {
                return None;
            }
            (self.get_field)(state, LUA_REGISTRYINDEX, VEC3.as_ptr());
            let same = (self.raw_equal)(state, -1, -2) != 0;
            (self.set_top)(state, -3);
            same.then(|| (self.to_userdata)(state, index).cast())
        }
    }

    // The number at `index`, if the argument there is one.
    //
    // # Safety
    // As for `vec3`.
    unsafe fn number(&self, state: *mut LuaState, index: c_int) -> Option<f64> {
        // SAFETY: the caller's contract.
        unsafe {
            ((self.kind)(state, index) == LUA_TNUMBER).then(|| (self.to_number)(state, index))
        }
    }

    // # Safety
    // As for `vec3`; `index` names an argument the call has.
    unsafe fn set_number(&self, state: *mut LuaState, index: c_int, value: f64) {
        // SAFETY: the caller's contract.
        unsafe {
            (self.push_number)(state, value);
            (self.replace)(state, index);
        }
    }
}

// `world:loadCell(x, y, player, callback)`: the script's (0, 0) becomes the spot's cell.
//
// # Safety
// The game's Lua calls it as the binding, with its state.
unsafe extern "C-unwind" fn load_cell(state: *mut LuaState) -> c_int {
    guarded((), || {
        let (Some(spot), Some(api)) = (armed_spot(&LOAD_ARMED), LUA.get()) else {
            return;
        };
        // SAFETY: the binding's arguments: the world, then x and y.
        unsafe {
            if api.number(state, 2) != Some(0.0)
                || api.number(state, 3) != Some(0.0)
                || !claim(&LOAD_ARMED)
            {
                return;
            }
            let [x, y] = spot.cell();
            api.set_number(state, 2, x);
            api.set_number(state, 3, y);
        }
    });
    call_original(&LOAD, state)
}

// `sm.physics.spherecast(from, to, radius, ignore)`: the script's downward cast at (16, 16) moves to the spot.
//
// # Safety
// As for `load_cell`.
unsafe extern "C-unwind" fn spherecast(state: *mut LuaState) -> c_int {
    guarded((), || {
        let (Some(spot), Some(api)) = (armed_spot(&CAST_ARMED), LUA.get()) else {
            return;
        };
        // SAFETY: the binding's first two arguments, each checked to be a Vec3 before its floats are read.
        unsafe {
            let (Some(from), Some(to)) = (api.vec3(state, 1), api.vec3(state, 2)) else {
                return;
            };
            let [gx, gy] = GAME_SPOT;
            if *from != [gx, gy, CAST_FROM] || *to != [gx, gy, -CAST_FROM] || !claim(&CAST_ARMED) {
                return;
            }
            for end in [from, to] {
                (*end)[0] = spot.x;
                (*end)[1] = spot.y;
            }
        }
    });
    call_original(&CAST, state)
}

// `sm.character.createCharacter(player, world, pos, yaw, pitch)`: at the spot, facing the camera's heading.
//
// # Safety
// As for `load_cell`.
unsafe extern "C-unwind" fn create_character(state: *mut LuaState) -> c_int {
    guarded((), || {
        let (Some(spot), Some(api)) = (armed_spot(&CREATE_ARMED), LUA.get()) else {
            return;
        };
        // SAFETY: the binding's third argument, checked to be a Vec3, then its yaw and pitch.
        unsafe {
            let Some(position) = api.vec3(state, 3) else {
                return;
            };
            if !claim(&CREATE_ARMED) {
                return;
            }
            let [x, y, z] = *position;
            let [gx, gy] = GAME_SPOT;
            if (x, y, z) == (gx, gy, MISSED_AT) {
                // The cast found no ground under the spot: keep the script's fallback height, at the spot.
                (*position)[0] = spot.x;
                (*position)[1] = spot.y;
                log::line(&format!(
                    "editor play: no ground under ({:.0}, {:.0}); the player starts {MISSED_AT} m up there",
                    spot.x, spot.y
                ));
            } else if !at(x, spot.x) || !at(y, spot.y) {
                return;
            } else {
                log::line(&format!(
                    "editor play: the player starts at ({x:.1}, {y:.1}, {z:.1}) under the camera"
                ));
            }
            (api.set_top)(state, 3);
            (api.push_number)(state, f64::from(spot.yaw));
            (api.push_number)(state, 0.0);
        }
    });
    call_original(&CREATE, state)
}

#[cfg(test)]
mod tests;
