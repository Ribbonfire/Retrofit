//! The physics levels the game's worlds run at, for Detailed and for a joining client's Gameplay page.
//!
//! The walk follows the list of worlds that the game tick's hang check walks, each world's PhysicsBase and the level
//! in it (`build::readout`). It runs on the main thread, from PlayState's GUI step. The hang check walks the same
//! list there without a lock, from PlayState's update (whose only caller is PlayState's vf10,
//! `PLAY_STATE_UPDATE_SLOT`), so the game also changes the list on that thread. The physics step writes the level, so
//! it is read as an atomic.

use std::sync::atomic::{AtomicU16, AtomicU32, Ordering};

use crate::game::build::{
    GUI_WORLDS_OFFSET, PHYSICS_LEVEL_OFFSET, WORLD_LIST_OFFSET, WORLD_NODE_WORLD_OFFSET,
    WORLD_PHYSICS_OFFSET,
};

/// The game's levels: 8 Advanced, 9 Smart, 10 Smart (Fast), 11 Advanced (Fast), and 0..7 Simple 1..8
/// (`text::level_tag`).
const LEVELS: u32 = 12;
/// A longer list is not the game's; the walk stops here.
const MOST_WORLDS: usize = 64;

/// The levels the last GUI step read, for a joining client's Gameplay page (`option_rows::host_set`).
static LAST: AtomicU16 = AtomicU16::new(0);

/// A set of levels, one bit each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Levels(u16);

impl Levels {
    /// Returns the set with `level` added. A value that is not one of the game's levels adds nothing.
    pub fn with(self, level: u32) -> Self {
        if level < LEVELS {
            Self(self.0 | 1 << level)
        } else {
            self
        }
    }

    /// Stores the set as the last step's.
    pub fn remember(self) {
        LAST.store(self.0, Ordering::Relaxed);
    }

    /// The levels the last GUI step read; empty before a world's step, or when the level is not read.
    pub fn last() -> Self {
        Self(LAST.load(Ordering::Relaxed))
    }

    /// Each level in the set, lowest first.
    pub fn each(self) -> impl Iterator<Item = u32> {
        (0..LEVELS).filter(move |level| self.0 & 1 << level != 0)
    }
}

/// The levels the worlds of the game at `gui` run at; empty while no world has physics.
///
/// # Safety
/// `gui` is the live object at PlayState's `PLAY_STATE_GUI_OFFSET`, read on the main thread from the GUI step.
pub unsafe fn running(gui: *const u8) -> Levels {
    // SAFETY: each object is live and holds a pointer at this offset (`build::readout`): the GUI by the caller's
    // contract, every later object because its pointer was read non-null from the previous one, and the list nodes
    // because the game links them.
    let read =
        |object: *const u8, offset: usize| unsafe { object.add(offset).cast::<*const u8>().read() };
    let mut levels = Levels::default();
    let owner = read(gui, GUI_WORLDS_OFFSET);
    if owner.is_null() {
        return levels;
    }
    let sentinel = read(owner, WORLD_LIST_OFFSET);
    if sentinel.is_null() {
        return levels;
    }
    let mut node = read(sentinel, 0);
    for _ in 0..MOST_WORLDS {
        if node.is_null() || node == sentinel {
            break;
        }
        let world = read(node, WORLD_NODE_WORLD_OFFSET);
        let physics = if world.is_null() {
            world
        } else {
            read(world, WORLD_PHYSICS_OFFSET)
        };
        if !physics.is_null() {
            // SAFETY: a live PhysicsBase's level, a 4-aligned u32 in an 8-aligned object, written by the physics step
            // from its own thread.
            let level =
                unsafe { AtomicU32::from_ptr(physics.add(PHYSICS_LEVEL_OFFSET).cast_mut().cast()) };
            levels = levels.with(level.load(Ordering::Relaxed));
        }
        node = read(node, 0);
    }
    levels
}
