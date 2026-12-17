//! A World Builder world of more than 1024 cells (32 x 32 by area) loads its ground around the player instead of all
//! at once (`game::build::big_maps::streamed`). The world settings builder jumps here once the world's bounds are
//! final; `decide` clears the static-terrain flag in the settings for such a world, and the builder continues with
//! the game's compare:
//!
//! ```text
//! frame 1     sub rsp, 0x20              ; the callee's home space; rsp stays 16-aligned for the call
//!             mov rcx, rdi               ; the settings
//!             mov rdx, rbp               ; the builder's frame
//!             mov rax, decide
//!             call rax
//!             add rsp, 0x20
//! frame 2     mov rax, <the compare's qword>
//!             cmp qword [rax], 0         ; the site's compare, whose flags the builder's jne reads
//!             jmp [resume]
//! ```
//!
//! It runs on the builder's frame, whose rsp is 16-aligned and fixed for the body. No volatile register is live at the
//! site: the game writes each one before reading it, rax included. The jump through memory leaves the flags as the
//! compare set them. The builder's digest pins both facts.

use std::ops::Range;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::game::build::{
    SCRIPT_GAVE_STATIC, STATIC_MOST_CELLS, StreamedTerrainSites, WORLD_BUILDER_MODES, settings,
};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::assembler::{Code, HOME_SPACE};
use crate::patch::code::{self, jump_to};
use crate::patch::stub::{self, Allocation, Frame, JumpedFrom};
use crate::{kill_switch, log};

/// Set, a big World Builder world's ground loads around the player; cleared by the kill switch, the game's terrain
/// is used.
static STREAMED: AtomicBool = AtomicBool::new(false);
/// Address of the exe's game mode.
static MODE_AT: AtomicUsize = AtomicUsize::new(0);
/// Set when our code panics; every world then keeps the game's terrain for the rest of the run.
static BROKEN: AtomicBool = AtomicBool::new(false);

const MOV_RCX_RDI: [u8; 3] = [0x48, 0x89, 0xf9];
const MOV_RDX_RBP: [u8; 3] = [0x48, 0x89, 0xea];
const CMP_QWORD_AT_RAX_0: [u8; 4] = [0x48, 0x83, 0x38, 0x00];

/// Points the world settings builder at `decide`, with code that `_pinned` keeps loaded for good, and returns the
/// code.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs the builder yet
/// (`code::write_near_jump`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &StreamedTerrainSites,
) -> Result<Range<usize>, InstallError> {
    let address = |rva: u32| image.place(rva).ok_or(InstallError::OutsideImage);
    let (Some(mode), Some(compared)) = (sites.mode_rva(), sites.settings_done_rva()) else {
        return Err(InstallError::Shape(
            "the world settings' builder's reads are not those discovery found",
        ));
    };
    let (mode, compared) = (address(mode)?, address(compared)?);
    let site = address(sites.settings_done.rva)?;
    let detour: Decide = decide;
    // SAFETY: the caller's contract; both globals are ones the builder itself reads.
    unsafe {
        install_at(
            site,
            &sites.settings_done.bytes,
            mode,
            compared,
            detour as usize,
        )
    }
}

/// `decide`'s signature: the settings (rdi at the site) and the builder's frame (rbp).
type Decide = unsafe extern "C" fn(*mut u8, *const u8);

// # Safety
// `site` holds `expected`, the builder's compare of the qword at `compared`, in a loaded image's code that stays
// loaded, with the builder's registers and frame; `mode` is the game mode's dword; `decide` is a `Decide` that stays
// loaded; no thread runs the site meanwhile.
unsafe fn install_at(
    site: usize,
    expected: &[u8],
    mode: usize,
    compared: usize,
    decide: usize,
) -> Result<Range<usize>, InstallError> {
    MODE_AT.store(mode, Ordering::SeqCst);
    let (code, frames) = assemble(decide, compared, site + expected.len());
    // SAFETY: the caller's contract; the code starts with the site's rsp and lowers it only in frame 1, by the
    // allocation that frame declares.
    let start = unsafe { stub::publish(&code, &frames, JumpedFrom::NearBody(site)) }
        .map_err(InstallError::at("the world settings' code"))?;
    STREAMED.store(true, Ordering::SeqCst);
    // SAFETY: the caller's contract; the code expects exactly the site's registers and stack.
    if let Err(error) = unsafe { code::write_near_jump(site as *mut u8, expected, start) } {
        STREAMED.store(false, Ordering::SeqCst);
        return Err(InstallError::at("the world settings' jump")(error));
    }
    // A kill switch that tripped before STREAMED was set had nothing to give back yet.
    if kill_switch::tripped() {
        give_back();
    }
    Ok(start..start + code.len())
}

/// Called when the kill switch trips: every world from the next one on keeps the game's terrain.
pub fn give_back() {
    STREAMED.store(false, Ordering::SeqCst);
}

fn assemble(decide: usize, compared: usize, resume: usize) -> (Vec<u8>, [Frame; 2]) {
    let mut code = Code::default();
    code.lower_stack(HOME_SPACE);
    let allocated_at = code.here() as u8;
    code.bytes(&MOV_RCX_RDI);
    code.bytes(&MOV_RDX_RBP);
    code.call(decide);
    code.raise_stack(HOME_SPACE);
    let replay_at = code.here();
    code.load_rax(compared);
    code.bytes(&CMP_QWORD_AT_RAX_0);
    code.bytes(&jump_to(resume));
    let frames = [
        Frame {
            range: 0..replay_at,
            allocation: Some(Allocation {
                ends_at: allocated_at,
                bytes: HOME_SPACE,
            }),
        },
        Frame {
            range: replay_at..code.here(),
            allocation: None,
        },
    ];
    (code.finish(), frames)
}

/// What the builder has set up for a world, as `decide` reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct World {
    mode: u32,
    script_gave_static: bool,
    is_static: bool,
    /// First x, last x, first y, last y, in cells; every bound is inside the world.
    bounds: [i32; 4],
}

impl World {
    fn cells(&self) -> i64 {
        let [least_x, most_x, least_y, most_y] = self.bounds.map(i64::from);
        (most_x - least_x + 1).max(0) * (most_y - least_y + 1).max(0)
    }

    /// Whether its ground should load around the player: a World Builder world of more than 1024 cells that the game
    /// made static and whose script did not set that itself.
    fn streams(&self) -> bool {
        WORLD_BUILDER_MODES.contains(&self.mode)
            && !self.script_gave_static
            && self.is_static
            && self.cells() > i64::from(STATIC_MOST_CELLS)
    }
}

// # Safety
// Called by the stub at the builder's settings-done site, on the builder's thread: `settings` is the settings the
// builder fills (rdi there), `frame` is its frame (rbp).
unsafe extern "C" fn decide(settings: *mut u8, frame: *const u8) {
    if !STREAMED.load(Ordering::Relaxed) || BROKEN.load(Ordering::Relaxed) {
        return;
    }
    let decided = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the caller's contract; the builder's digest pins these offsets (`build::big_maps::streamed`), and
        // the builder itself reads the game mode's dword.
        let world = unsafe {
            World {
                mode: (MODE_AT.load(Ordering::Relaxed) as *const u32).read(),
                script_gave_static: frame.offset(SCRIPT_GAVE_STATIC as isize).read() != 0,
                is_static: settings.add(settings::STATIC).read() != 0,
                bounds: (settings.add(settings::BOUNDS) as *const [i32; 4]).read_unaligned(),
            }
        };
        if world.streams() {
            // SAFETY: the caller's contract: the settings the builder fills, on its thread.
            unsafe { settings.add(settings::STATIC).write(0) };
            log::line(&streamed_line(world));
        }
    }));
    if decided.is_err() && !BROKEN.swap(true, Ordering::Relaxed) {
        log::line(
            "big maps: Retrofit's code panicked deciding a world's terrain; every world keeps the game's from now on",
        );
    }
}

fn streamed_line(world: World) -> String {
    let [least_x, most_x, least_y, most_y] = world.bounds;
    format!(
        "big maps: a {} x {} world ({} cells, past {STATIC_MOST_CELLS}): its ground loads round the player, not all at once",
        most_x - least_x + 1,
        most_y - least_y + 1,
        world.cells()
    )
}

#[cfg(test)]
mod tests;
