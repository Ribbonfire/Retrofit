//! Keeps Physics Quality at Advanced (or Advanced (Fast)) when the game would drop it to Smart.
//!
//! The game drops the level in two places (`game::build::level`): the world's level read and the setting's check.
//! Each is patched to jump to a stub (`thunk`) that runs the game's own test and continues down the game's path,
//! counting what it sees. With the hold on and the level at one of the Advanced settings, the stub takes the branch
//! the game takes for any other level instead: the world keeps its level, the saved setting is untouched, and no
//! "Physics hung!" notice appears. The stubs read `KEEP` at every hung step, so a toggle takes effect from the next
//! one. The hold is switched by an ini key read at startup and by a row under Physics Quality on the options page
//! (`row`).

use std::fmt;
use std::ops::Range;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::game::build::{LevelCheck, LevelHoldSites, Site};
use crate::game::image::Image;
use crate::kill_switch;
use crate::module::Pinned;
use crate::patch::code::{self, PatchError};
use crate::patch::stub::{self, Frame, JumpedFrom, PublishError};
use crate::stats::{self, LevelCounters};

pub(crate) mod from_host;
pub(crate) mod host_row;
mod labels;
pub mod row;
mod thunk;

pub use thunk::RING_QWORDS;

const WORLD_READ: &str = "the world's level read";
const SETTING_CHECK: &str = "the setting's check at Advanced";

/// Whether the hold is on. Both stubs read this byte at every hung step.
static KEEP: AtomicBool = AtomicBool::new(false);
/// Set once both stubs are in. Holding only one drop would keep the world at Advanced while saving Smart for the next
/// load, or the reverse, so the hold needs both.
static INSTALLED: OnceLock<()> = OnceLock::new();

pub fn is_kept() -> bool {
    KEEP.load(Ordering::Relaxed)
}

/// Turns the hold on or off. Returns false and changes nothing unless both stubs are installed and the kill switch
/// has not tripped.
pub fn set_kept(keep: bool) -> bool {
    if INSTALLED.get().is_none() || kill_switch::tripped() {
        return false;
    }
    KEEP.store(keep, Ordering::SeqCst);
    // The kill switch may have tripped between the check above and the store; if so, undo it.
    if kill_switch::tripped() {
        KEEP.store(false, Ordering::SeqCst);
        return false;
    }
    true
}

/// Turns the hold off for the rest of the session. The kill switch calls this when it trips.
pub fn give_back() {
    KEEP.store(false, Ordering::SeqCst);
}

#[derive(Debug)]
pub enum InstallError {
    AlreadyInstalled,
    OutsideImage,
    /// A site's bytes are not the shape its stub is built for, so discovery accepted a different function body.
    /// This is a Retrofit bug.
    Shape(&'static str),
    Publish(&'static str, PublishError),
    Patch(&'static str, PatchError),
    /// The setting's check refused its jump after the world's read was patched. The world's stub then runs alone,
    /// only counting, and the game still drops the level.
    SettingAlone(PatchError, Range<usize>),
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyInstalled => f.write_str("the level stubs were installed before"),
            Self::OutsideImage => f.write_str("a drop site lies outside the exe's image"),
            Self::Shape(site) => write!(
                f,
                "{site} is not the shape its stub is cut for (a Retrofit bug)"
            ),
            Self::Publish(site, error) => write!(f, "the stub for {site}: {error}"),
            Self::Patch(site, error) => write!(f, "{site}: {error}"),
            Self::SettingAlone(error, _) => write!(
                f,
                "{SETTING_CHECK}: {error}; the world's stub counts alone and holds nothing"
            ),
        }
    }
}

/// Code ranges of the two stubs, for the fault watch.
pub struct Stubs {
    pub world: Range<usize>,
    pub setting: Range<usize>,
}

/// Points both drop sites at their stubs, which count into `stats::LEVEL`. The game keeps control of the level until
/// `set_kept`. Both stubs are published before either site is patched, so a publish failure leaves the game untouched.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs either site while it is
/// written (`code::write_near_jump`): the physics step and the game tick run only once a world loads.
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &LevelHoldSites,
) -> Result<Stubs, InstallError> {
    if INSTALLED.get().is_some() {
        return Err(InstallError::AlreadyInstalled);
    }
    let address = |site: &Site| image.place(site.rva).ok_or(InstallError::OutsideImage);
    let counters: &LevelCounters = &stats::LEVEL;
    let world = DropSite {
        name: WORLD_READ,
        site: address(&sites.world_read)?,
        expected: &sites.world_read.bytes,
        check: sites.world_check().ok_or(InstallError::Shape(WORLD_READ))?,
        targets: thunk::Targets {
            drop: address(&sites.world_drop)?,
            skip: address(&sites.world_skip)?,
            keep: KEEP.as_ptr() as usize,
            hung: counters.world_hung.as_ptr() as usize,
            held: counters.world_held.as_ptr() as usize,
            ring: Some(counters.ring.as_ptr() as usize),
        },
    };
    let setting = DropSite {
        name: SETTING_CHECK,
        site: address(&sites.setting_check)?,
        expected: &sites.setting_check.bytes,
        check: sites
            .setting_check()
            .ok_or(InstallError::Shape(SETTING_CHECK))?,
        targets: thunk::Targets {
            drop: address(&sites.setting_drop)?,
            skip: address(&sites.setting_skip)?,
            keep: KEEP.as_ptr() as usize,
            hung: counters.setting_hung.as_ptr() as usize,
            held: counters.setting_held.as_ptr() as usize,
            ring: None,
        },
    };
    // SAFETY: the caller's contract.
    let (world_stub, setting_stub) = unsafe { (world.publish()?, setting.publish()?) };
    // SAFETY: as above.
    unsafe { world.write(&world_stub) }.map_err(|error| InstallError::Patch(WORLD_READ, error))?;
    // SAFETY: as above.
    unsafe { setting.write(&setting_stub) }
        .map_err(|error| InstallError::SettingAlone(error, world_stub.clone()))?;
    INSTALLED
        .set(())
        .map_err(|()| InstallError::AlreadyInstalled)?;
    Ok(Stubs {
        world: world_stub,
        setting: setting_stub,
    })
}

/// One drop site and its stub's targets.
struct DropSite<'a> {
    name: &'static str,
    site: usize,
    expected: &'a [u8],
    check: LevelCheck<'a>,
    targets: thunk::Targets,
}

impl DropSite<'_> {
    // If the site then refuses the jump, the stub stays unused: published code is never freed.
    //
    // # Safety
    // `site` holds `expected` in a loaded image's code, framed as the drop site the stub is cut for.
    unsafe fn publish(&self) -> Result<Range<usize>, InstallError> {
        let code = thunk::assemble(self.check, self.targets);
        let frames = [Frame {
            range: 0..code.len(),
            allocation: None,
        }];
        // SAFETY: the caller's contract. The stub does not touch the stack, so it runs on the site's rsp. Neither site
        // has room for a far jump, so the stub is placed within near-jump reach.
        let start = unsafe { stub::publish(&code, &frames, JumpedFrom::NearBody(self.site)) }
            .map_err(|error| InstallError::Publish(self.name, error))?;
        Ok(start..start + code.len())
    }

    // # Safety
    // As for `publish`, `stub` its result, and no other thread runs the site meanwhile.
    unsafe fn write(&self, stub: &Range<usize>) -> Result<(), PatchError> {
        // SAFETY: the caller's contract; the stub expects exactly the site's registers and stack.
        unsafe { code::write_near_jump(self.site as *mut u8, self.expected, stub.start) }
    }
}

#[cfg(test)]
mod tests;
