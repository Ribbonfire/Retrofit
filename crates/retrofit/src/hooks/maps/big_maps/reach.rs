//! The World Builder's own draw distance.
//!
//! In a world that needs the window, how far ground and objects load around the camera is an editor setting rather
//! than the player's graphics level. The ground's window counts regions and keeps its own region list for the editor
//! (`ground`); the objects' window reads the editor's radii and cell counts while it runs for the editor's part
//! (`objects`). Every other part, including those of a world in play, behaves as the game has it.
//!
//! Objects stop at `OBJECTS_MOST_METRES`: past it the render scene's 16384 culling groups overflow and objects go
//! missing (measured with the ground loaded whole). The ground can reach the far side of the largest world.

mod ground;
mod objects;

use std::fmt;
use std::ops::{Range, RangeInclusive};
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use super::window::Bounds;
use crate::game::build::{
    CELL_METRES, LEVELS, MOST_CELLS, REGION_METRES, ReachSites, ReachTables, SIZES, surface,
};
use crate::game::image::{Image, Section};
use crate::log;
use crate::patch::call::RetargetError;

/// The range of the setting in metres: from a few regions to the far side of the largest world.
pub const METRES: RangeInclusive<u32> = 1000..=(MOST_CELLS * CELL_METRES) as u32;
pub const DEFAULT_METRES: u32 = 4000;
/// The farthest objects load, whatever the distance.
pub const OBJECTS_MOST_METRES: u32 = 4000;

static DISTANCE: AtomicU32 = AtomicU32::new(DEFAULT_METRES);
static INSTALLED: OnceLock<Installed> = OnceLock::new();

struct Installed {
    /// The ground code's block (`ground::block`).
    ground: usize,
    /// The squared radii of the game's top graphics level, small to huge.
    top: [f32; SIZES],
}

/// What the windows read for the editor at a given distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    /// Ground regions per side.
    pub regions: i32,
    /// The objects' squared radii; every level gets the same row.
    pub radii: [f32; LEVELS * SIZES],
    /// Object cells walked per side, the same at every level.
    pub cells: [i32; LEVELS],
}

impl Reach {
    /// The reach at `metres`, clamped to `METRES`. Object sizes keep the proportions of `top`, the squared radii of
    /// the game's top level, small to huge.
    pub fn at(metres: u32, top: [f32; SIZES]) -> Self {
        let metres = metres.clamp(*METRES.start(), *METRES.end());
        let regions_out = metres.div_ceil(REGION_METRES as u32) as i32;
        let objects = metres.min(OBJECTS_MOST_METRES) as f32;
        let scale = objects * objects / top[SIZES - 1];
        let row = top.map(|squared| squared * scale);
        let cells = (2.0 * objects / CELL_METRES as f32).ceil() as i32 + 1;
        Self {
            regions: 2 * regions_out + 1,
            radii: std::array::from_fn(|index| row[index % SIZES]),
            cells: [cells; LEVELS],
        }
    }
}

#[derive(Debug)]
pub enum InstallError {
    /// An RVA from discovery lies outside the image: a Retrofit bug.
    OutsideImage(u32),
    /// The sites do not have the shape discovery pins and this code expects: a Retrofit bug.
    Shape,
    /// The objects' tables lie outside the exe's writable data, where a game update may have moved them.
    Tables,
    /// The game's top level has no usable radius for huge objects to scale from.
    Top,
    AlreadyInstalled,
    /// The ground code is not installed. The objects' window calls are already ours and lead to the game's rows.
    Ground(ground::InstallError),
    Objects(RetargetError),
}

impl InstallError {
    /// The ground's stubs, when the error left some of the game's code jumping to them. That stays for good, so they
    /// are watched for faults like installed stubs.
    pub fn code_left(&self) -> Option<Range<usize>> {
        match self {
            Self::Ground(ground::InstallError::Write(_, _, stubs)) => Some(stubs.clone()),
            _ => None,
        }
    }
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutsideImage(rva) => write!(
                f,
                "RVA {rva:#x} lies outside the game's exe (a Retrofit bug)"
            ),
            Self::Shape => {
                f.write_str("the draw distance's sites are not the windows' (a Retrofit bug)")
            }
            Self::Tables => f.write_str("the objects' tables are not in the game's writable data"),
            Self::Top => f.write_str("the game's top graphics level has no objects' radius"),
            Self::AlreadyInstalled => f.write_str("installed twice (a Retrofit bug)"),
            Self::Ground(error) => error.fmt(f),
            Self::Objects(error) => write!(f, "the objects' window's calls: {error}"),
        }
    }
}

/// Sets the distance, clamped to `METRES`, from the windows' next update on.
pub fn set_distance(metres: u32) {
    DISTANCE.store(
        metres.clamp(*METRES.start(), *METRES.end()),
        Ordering::Relaxed,
    );
}

pub fn distance() -> u32 {
    DISTANCE.load(Ordering::Relaxed)
}

/// Points the ground window's sites and the objects' window calls at the editor's reach, with code that stays loaded
/// for good, and returns the ground's stubs. Until `follow` names the editor's parts, every window behaves as the
/// game's.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs that code yet
/// (`ground::install`, `call::retarget_all`).
pub unsafe fn install(image: &Image, sites: &ReachSites) -> Result<Range<usize>, InstallError> {
    let address = |rva: u32| image.place(rva).ok_or(InstallError::OutsideImage(rva));
    let tables = sites.tables().ok_or(InstallError::Shape)?;
    if !in_writable_data(image, tables) {
        return Err(InstallError::Tables);
    }
    let radii = address(tables.radii_rva)?;
    let cells = address(tables.cells_rva)?;
    // SAFETY: the game's radii table, `LEVELS` x `SIZES` f32 in the exe's writable data (checked above). Its top row
    // as the image holds it gives the proportions the editor's rows keep.
    let game_radii = unsafe { (radii as *const [f32; LEVELS * SIZES]).read_unaligned() };
    let top: [f32; SIZES] = std::array::from_fn(|size| game_radii[(LEVELS - 1) * SIZES + size]);
    if !top[SIZES - 1].is_normal() || top[SIZES - 1].is_sign_negative() {
        return Err(InstallError::Top);
    }
    if INSTALLED.get().is_some() {
        return Err(InstallError::AlreadyInstalled);
    }
    let ground_sites = ground::Sites {
        regions: address(sites.regions_load.rva)?,
        store: address(sites.list_store.rva)?,
        sort: address(sites.list_sort.rva)?,
        walk: address(sites.list_walk.rva)?,
        release: address(sites.list_release.rva)?,
    };
    let objects_tables = objects::Tables { radii, cells };
    let calls = [
        address(sites.windows_call.rva)?,
        address(sites.centre_now_call.rva)?,
    ];
    let window = address(tables.window_rva)?;
    // SAFETY: the caller's contract; the objects' window calls reach `window`, which discovery accepted.
    unsafe { objects::install(calls, window, objects_tables) }.map_err(InstallError::Objects)?;
    // SAFETY: the caller's contract; the regions' table lies where the load read it, 16-aligned as `movdqa` needs.
    let (block, stubs) =
        unsafe { ground::install(ground_sites, sites, address(tables.regions_rva)?) }
            .map_err(InstallError::Ground)?;
    INSTALLED
        .set(Installed { ground: block, top })
        .map_err(|_| InstallError::AlreadyInstalled)?;
    Ok(stubs)
}

// Whether both tables lie in one of the exe's writable sections.
fn in_writable_data(image: &Image, tables: ReachTables) -> bool {
    let writable = |rva, len| image.within(rva, len, Section::is_writable);
    writable(tables.radii_rva, LEVELS * SIZES * 4) && writable(tables.cells_rva, LEVELS * 4)
}

/// Gives the ground and objects of the editor's `surface` the editor's reach, inside `bounds`.
///
/// # Safety
/// `surface` is the editor's terrain surface, on the thread that runs the editor's update, while no update of its
/// parts runs (SetCentre has waited for it).
pub unsafe fn follow(surface: *mut u8, bounds: Bounds) {
    let Some(installed) = INSTALLED.get() else {
        return;
    };
    let reach = Reach::at(distance(), installed.top);
    // SAFETY: the caller's contract; the surface holds its parts' pointers there, null for a missing part.
    let [ground_part, objects_part] = [surface::GROUND, surface::ASSETS]
        .map(|offset| unsafe { surface.add(offset).cast::<usize>().read_unaligned() });
    let metres = |cells: i32| cells * CELL_METRES;
    let block = installed.ground;
    let bounds = [
        metres(bounds.x[0]),
        metres(bounds.x[1]),
        metres(bounds.y[0]),
        metres(bounds.y[1]),
    ];
    // SAFETY: the block is ours, `ground::block::LEN` bytes from a page start, so each field is aligned. The ground
    // code reads it only while the window runs, which it does not now (the caller's contract).
    unsafe {
        atomic_i32(block + ground::block::COUNT).store(reach.regions, Ordering::Relaxed);
        for (index, metres) in bounds.into_iter().enumerate() {
            atomic_i32(block + ground::block::BOUNDS + 4 * index).store(metres, Ordering::Relaxed);
        }
        atomic_usize(block + ground::block::EDITOR).store(ground_part, Ordering::Release);
    }
    objects::follow(objects_part, reach);
    *followed() = Some(Instant::now());
    WATCH.get_or_init(|| {
        if let Err(error) = thread::Builder::new()
            .name("retrofit editor reach".to_owned())
            .spawn(watch)
        {
            log::line(&format!(
                "big maps: no watch over the editor's reach ({error}); leaving the editor keeps it until a world opens"
            ));
        }
    });
}

/// Hands every window back to the game: the editor's world fits, the window was closed, or the editor is gone. A
/// window running meanwhile, on any thread, follows the game's path from its next region on (a ground run that has
/// already taken the list finishes with it).
pub fn forget() {
    *followed() = None;
    let Some(installed) = INSTALLED.get() else {
        return;
    };
    // SAFETY: the block is ours and stays allocated.
    unsafe { atomic_usize(installed.ground + ground::block::EDITOR) }.store(0, Ordering::Release);
    objects::forget();
}

/// How long the editor's parts keep its reach without a SetCentre from the editor. The editor calls it every frame
/// while it has a surface (the call at 0x10b6b34 follows a test of `[editor + 0x20]`), so a second without one
/// means the editor is gone and the freed addresses of its parts may be reused by the next world. They are dropped
/// before a world in play can get them.
const STALE: Duration = Duration::from_secs(1);
const WATCH_EVERY: Duration = Duration::from_millis(250);

static FOLLOWED: Mutex<Option<Instant>> = Mutex::new(None);
static WATCH: OnceLock<()> = OnceLock::new();

fn followed() -> MutexGuard<'static, Option<Instant>> {
    FOLLOWED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn is_stale(last: Option<Instant>, now: Instant) -> bool {
    last.is_some_and(|last| now.saturating_duration_since(last) > STALE)
}

fn watch() {
    loop {
        thread::sleep(WATCH_EVERY);
        let stale = is_stale(*followed(), Instant::now());
        if stale {
            forget();
        }
    }
}

// # Safety
// `address` is 4-aligned and stays allocated.
unsafe fn atomic_i32(address: usize) -> &'static AtomicI32 {
    // SAFETY: the caller's contract; every Rust access to the field is atomic.
    unsafe { AtomicI32::from_ptr(address as *mut i32) }
}

// # Safety
// `address` is 8-aligned and stays allocated.
unsafe fn atomic_usize(address: usize) -> &'static AtomicUsize {
    // SAFETY: as above.
    unsafe { AtomicUsize::from_ptr(address as *mut usize) }
}

#[cfg(test)]
mod tests;
