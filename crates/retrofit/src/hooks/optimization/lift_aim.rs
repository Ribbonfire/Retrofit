//! Cuts the lift tool's per-frame check of a creation down to one part of each kind.
//!
//! While the lift points at a creation or carries one, its script loops over all the parts every frame and stops at the
//! first that cannot be lifted. For each part the game makes a script object and answers one call, in which it looks up
//! the part by its id and the kind by its uuid. For a creation of 20 000 parts that takes 10 ms or more. The answer
//! depends only on the part's body and kind, so one part of each kind is enough for a body.
//!
//! The script gets the parts from `getShapes`, and the lever hooks the call by which that function finds its body. If
//! the lift's script is asking, `getShapes` receives a stand-in body with one part of each kind in its list, and builds
//! the script's table from that. Other callers get the whole list.
//!
//! The lever cannot see what a script does with the table. At install it reads the lift's script and looks for the loop
//! it knows, comparing everything but whitespace. Only calls from those lines get the short list, and a script with a
//! different loop is left alone.
//!
//! In check mode the script gets the whole list, and the game's answer for all the parts is compared with its answer
//! for the short list.

use std::cell::RefCell;
use std::ffi::{CStr, c_int};
use std::fmt;
use std::mem;
use std::path::Path;
use std::ptr;
use std::sync::OnceLock;

use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

use crate::config::LeverMode;
use crate::game::build::LiftAimSites;
use crate::game::creation::{Body, Shape, ShapeFlagsFn, Shared};
use crate::game::image::Image;
use crate::game::lua::{self, CallerApi, LuaDebug, LuaState};
use crate::hooks;
use crate::hooks::optimization::kinds::{Met, fetch};
use crate::module::Pinned;
use crate::patch::call;
use crate::speed_up;
use crate::stats::{self, LiftAimCounters};

#[cfg(test)]
mod tests;

/// The name the game loads the lift's script under, and the file's path in the game's folder.
const SCRIPT: &[u8] = b"$GAME_DATA/Scripts/game/Lift.lua";
const SCRIPT_FILE: &str = "Data/Scripts/game/Lift.lua";

/// The loop over a body's parts: its number of lines, and their FNV-1a hash without whitespace.
const LOOP_LINES: usize = 6;
const LOOP_HASH: u64 = 0x3b81_b4f2_4a0f_443f;

/// The bit in a shape's flags that keeps it off the lift.
const NOT_LIFTABLE: u8 = 1 << 4;

/// How far ahead of its turn a shape's record is fetched from memory. The shape itself, which says where the record is, is
/// fetched twice as far ahead.
const AHEAD: usize = 16;

/// Finds the body that is a script function's argument, or raises the script's error.
type BodyArgumentFn =
    unsafe extern "C-unwind" fn(*mut Shared<Body>, *mut LuaState, c_int, u8) -> *mut Shared<Body>;

struct Hook {
    body_argument: BodyArgumentFn,
    flags: ShapeFlagsFn,
    lua: CallerApi,
    /// The first line of each such loop in the lift's script.
    loops: Vec<c_int>,
    mode: LeverMode,
}

// Set once, before the call reaches the detour.
static HOOK: OnceLock<Hook> = OnceLock::new();

thread_local! {
    // `getShapes` reads this after the detour has returned, so it has to outlive the call.
    static SHORT: RefCell<Box<Short>> = RefCell::new(Box::new(Short::new()));
}

#[derive(Debug)]
pub enum InstallError {
    Hook(hooks::InstallError),
    NoLuaDll,
    MissingExport(&'static CStr),
    /// The lift's script could not be read.
    NoScript(std::io::Error),
    /// The script does not contain the loop the lever knows.
    OtherScript,
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Hook(error) => error.fmt(f),
            Self::NoLuaDll => write!(f, "{} is not loaded", lua::DLL_NAME),
            Self::MissingExport(name) => write!(
                f,
                "{} has no export {}",
                lua::DLL_NAME,
                name.to_string_lossy()
            ),
            Self::NoScript(error) => write!(f, "{SCRIPT_FILE} could not be read ({error})"),
            Self::OtherScript => write!(
                f,
                "{SCRIPT_FILE} has another loop over the parts than the one Retrofit knows"
            ),
        }
    }
}

impl From<hooks::InstallError> for InstallError {
    fn from(error: hooks::InstallError) -> Self {
        Self::Hook(error)
    }
}

/// Points the call by which `getShapes` finds its body at the detour, which `_pinned` keeps loaded for good.
/// `game_folder` holds the game's `Data`. `mode` is on or check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no script runs yet, so no thread runs the call while
/// it is rewritten (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &LiftAimSites,
    game_folder: &Path,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let place = |rva| {
        image
            .place(rva)
            .ok_or(InstallError::Hook(hooks::InstallError::OutsideImage))
    };
    let script =
        std::fs::read_to_string(game_folder.join(SCRIPT_FILE)).map_err(InstallError::NoScript)?;
    let loops = loops_in(&script);
    if loops.is_empty() {
        return Err(InstallError::OtherScript);
    }
    // SAFETY: the name is a NUL-terminated wide string; no module is loaded by this call.
    let lua_dll = unsafe { GetModuleHandleW(lua::DLL_NAME_W) };
    if lua_dll.is_null() {
        return Err(InstallError::NoLuaDll);
    }
    let lua = CallerApi::resolve(lua_dll).map_err(InstallError::MissingExport)?;
    let function = place(sites.body_argument.rva)?;
    let flags = place(sites.shape_flags.rva)?;
    let site = place(sites.body_argument_call.rva)?;
    // SAFETY: discovery matched the whole bodies of both functions, which fixes the arguments they take.
    let (body_argument, flags) = unsafe {
        (
            mem::transmute::<usize, BodyArgumentFn>(function),
            mem::transmute::<usize, ShapeFlagsFn>(flags),
        )
    };
    HOOK.set(Hook {
        body_argument,
        flags,
        lua,
        loops,
        mode,
    })
    .map_err(|_| hooks::InstallError::AlreadyInstalled)?;
    let detour: BodyArgumentFn = detour;
    // SAFETY: the caller's contract. The detour has the signature of the function it replaces.
    unsafe { call::retarget(site as *mut u8, function, detour as usize) }
        .map_err(hooks::InstallError::at("getShapes"))?;
    Ok(())
}

/// Returns the line numbers in `script` at which the loop over a body's parts starts.
fn loops_in(script: &str) -> Vec<c_int> {
    let lines: Vec<&str> = script.lines().collect();
    lines
        .windows(LOOP_LINES)
        .zip(1..)
        .filter(|(window, _)| hash(window) == LOOP_HASH)
        .map(|(_, number)| number)
        .collect()
}

fn hash(lines: &[&str]) -> u64 {
    lines
        .iter()
        .flat_map(|line| {
            line.bytes()
                .filter(|byte| !byte.is_ascii_whitespace())
                .chain(*b"\n")
        })
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

// # Safety
// Called where `getShapes` finds its body, with the call's arguments. A Lua error leaves from the game's function,
// before the detour holds anything.
unsafe extern "C-unwind" fn detour(
    found: *mut Shared<Body>,
    state: *mut LuaState,
    index: c_int,
    strict: u8,
) -> *mut Shared<Body> {
    // Set before the call was retargeted.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the game's own arguments.
    let answer = unsafe { (hook.body_argument)(found, state, index, strict) };
    let mode = speed_up::lever(hook.mode);
    // SAFETY: `getShapes` runs in this state, and a script called it.
    if mode != LeverMode::Off && unsafe { the_lift_asks(hook, state) } {
        SHORT.with_borrow_mut(|short| {
            // SAFETY: the game has just written a live body to `found`, and its shapes do not change while a script
            // runs. The stand-in lives as long as the thread, and `getShapes` only reads its list.
            unsafe { shorten(hook.flags, mode, &stats::LIFT_AIM, short, &mut *found) };
        });
    }
    answer
}

/// Whether the running function was called from the first line of one of the lift's loops.
///
/// # Safety
/// `state` runs a C function that a script called.
unsafe fn the_lift_asks(hook: &Hook, state: *mut LuaState) -> bool {
    let mut caller = LuaDebug::new();
    // SAFETY: the caller's contract. Level 1 is the caller of the running function. `Sl` fills in the line and the name
    // of the source, which lives as long as the function.
    unsafe {
        (hook.lua.get_stack)(state, 1, &mut caller) != 0
            && (hook.lua.get_info)(state, c"Sl".as_ptr(), &mut caller) != 0
            && !caller.source.is_null()
            && is_loop(
                &hook.loops,
                CStr::from_ptr(caller.source),
                caller.current_line,
            )
    }
}

fn is_loop(loops: &[c_int], source: &CStr, line: c_int) -> bool {
    // Lua puts a mark before a name that is not the source text itself.
    let source = source.to_bytes();
    let name = source.strip_prefix(b"@").or(source.strip_prefix(b"="));
    name.unwrap_or(source) == SCRIPT && loops.contains(&line)
}

/// A stand-in for a body, for callers that only read its list. The list has one shape of each kind.
struct Short {
    shapes: Vec<Shared<Shape>>,
    body: Body,
    /// A kind evicted from here is listed twice, which gives the same answer.
    met: Met,
}

impl Short {
    fn new() -> Self {
        // SAFETY: a body is declared here as bytes and pointers, for which zero is valid.
        let body = unsafe { mem::zeroed() };
        Self {
            shapes: Vec::new(),
            body,
            met: Met::new(),
        }
    }

    /// Collects one shape of each kind from `body`. Returns false if a shape has no part record or names another body,
    /// whose flags it would then have.
    ///
    /// # Safety
    /// `body` is live and its shapes do not change during the call.
    unsafe fn take(&mut self, body: *const Body) -> bool {
        self.shapes.clear();
        self.met.forget();
        // SAFETY: the caller's contract: the list's own bounds.
        let all = unsafe { (*body).shapes() };
        for (number, shape) in all.iter().enumerate() {
            if let Some(far) = all.get(number + 2 * AHEAD) {
                // SAFETY: a shape in the list is live. Only the fields' places are taken here.
                let (part, body) =
                    unsafe { (&raw const (*far.object).part, &raw const (*far.object).body) };
                fetch(part);
                fetch(body);
            }
            if let Some(near) = all.get(number + AHEAD) {
                // SAFETY: a shape in the list is live.
                fetch(unsafe { (*near.object).part });
            }
            // SAFETY: a shape in the list is live.
            let (part, holder) = unsafe { ((*shape.object).part, (*shape.object).body.object) };
            if part.is_null() || !ptr::eq(holder, body) {
                return false;
            }
            // SAFETY: a live shape's record is its own and lives with it.
            let kind = unsafe { (*part).kind };
            if self.met.is_new(kind) {
                self.shapes.push(*shape);
            }
        }
        true
    }
}

/// Replaces the body in `found` with the stand-in in `short`. In check mode it only compares the answers.
///
/// # Safety
/// `found` holds a live body whose shapes do not change during the call, and `flags` is the game's function.
unsafe fn shorten(
    flags: ShapeFlagsFn,
    mode: LeverMode,
    counters: &LiftAimCounters,
    short: &mut Short,
    found: &mut Shared<Body>,
) {
    let body = found.object;
    counters.lists.bump();
    // SAFETY: the caller's contract.
    if body.is_null() || !unsafe { short.take(body) } {
        counters.others.bump();
        return;
    }
    // SAFETY: the caller's contract.
    let all = unsafe { (*body).shapes() };
    counters.parts.add(all.len() as u64);
    counters.kinds.add(short.shapes.len() as u64);
    if mode == LeverMode::On {
        let bounds = short.shapes.as_ptr_range();
        (short.body.first, short.body.end) = (bounds.start, bounds.end);
        // The control block stays the real body's, so that is the reference released afterwards.
        found.object = &raw mut short.body;
        return;
    }
    let liftable = |shapes: &[Shared<Shape>]| {
        shapes.iter().all(|shape| {
            let mut room = 0;
            // SAFETY: a shape of the live body.
            unsafe { *flags(shape.object, &mut room) & NOT_LIFTABLE == 0 }
        })
    };
    if liftable(all) == liftable(&short.shapes) {
        counters.equal.bump();
    } else {
        counters.differed.bump();
    }
}
