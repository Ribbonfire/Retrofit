//! Tests a creation's parts against a view four at a time, where the game tests them one by one.
//!
//! For every view of a frame (the camera and each shadow map) the game walks the groups of parts in sight and lists the
//! parts that are visible, one part and one float at a time. A group is one thread's work, and a whole building can be
//! one group. On a building of 29 000 parts the main thread spends half its time waiting for the drawing, and most of
//! the work in that wait is this test.
//!
//! The game hands each kind of group to its scheduler as a task with a function pointer. The two `lea` instructions
//! that load those functions' addresses are retargeted to `wide_detour` and `narrow_detour`, which walk the same groups
//! and append the same parts to the same lists in the same order. `sight` holds the test and explains why its answers
//! are the game's.
//!
//! In check mode the game's function fills the list, and what it appended is compared with what ours would have.
//!
//! Nothing here logs: each task bumps counters in `stats`, and the log writer thread reports them.

use std::mem;
use std::slice;
use std::sync::OnceLock;
use std::sync::atomic::Ordering;

use crate::config::LeverMode;
use crate::game::build::PartCullSites;
use crate::game::cull::{Group, Job, NarrowGroup, Task, WideGroup};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::module::Pinned;
use crate::patch::lea;
use crate::speed_up;
use crate::stats::{self, PartCullCounters};

mod sight;
#[cfg(test)]
mod tests;

type TaskFn = unsafe extern "C-unwind" fn(*const Task);

/// Visible parts collected on the stack before they are appended together.
const BATCH: usize = 256;

struct Hook {
    wide: TaskFn,
    narrow: TaskFn,
    mode: LeverMode,
}

// Set once, before either load is retargeted.
static HOOK: OnceLock<Hook> = OnceLock::new();

/// Retargets the two address loads to the detours, which `_pinned` keeps loaded for good. `mode` is on or check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no thread runs either load yet (`lea::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &PartCullSites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let (wide, narrow) = (address(sites.wide.rva)?, address(sites.narrow.rva)?);
    let (wide_load, narrow_load) = (
        address(sites.wide_load.rva)?,
        address(sites.narrow_load.rva)?,
    );
    // SAFETY: discovery matched both functions' whole bodies, and each takes only the task.
    let hook = unsafe {
        Hook {
            wide: mem::transmute::<usize, TaskFn>(wide),
            narrow: mem::transmute::<usize, TaskFn>(narrow),
            mode,
        }
    };
    HOOK.set(hook).map_err(|_| InstallError::AlreadyInstalled)?;
    let load = |site: usize, expected, detour: TaskFn| lea::Load {
        site: site as *mut u8,
        expected,
        target: detour as usize,
    };
    let loads = [
        load(wide_load, wide, wide_detour),
        load(narrow_load, narrow, narrow_detour),
    ];
    // SAFETY: the caller's contract. The scheduler calls the detours as it would the game's functions, with the task.
    unsafe { lea::retarget_all(&loads) }.map_err(InstallError::at("the cull's two tasks"))
}

fn hook() -> &'static Hook {
    // Set before the loads were retargeted. Without the game's functions no part would be drawn.
    HOOK.get().unwrap_or_else(|| std::process::abort())
}

// # Safety
// Called by the game's scheduler with its task.
unsafe extern "C-unwind" fn wide_detour(task: *const Task) {
    let hook = hook();
    // SAFETY: the game's own argument.
    unsafe {
        run::<WideGroup>(
            task,
            hook.wide,
            speed_up::lever(hook.mode),
            &stats::PART_CULL,
        );
    }
}

// # Safety
// As for `wide_detour`.
unsafe extern "C-unwind" fn narrow_detour(task: *const Task) {
    let hook = hook();
    // SAFETY: the game's own argument.
    unsafe {
        run::<NarrowGroup>(
            task,
            hook.narrow,
            speed_up::lever(hook.mode),
            &stats::PART_CULL,
        );
    }
}

/// Runs one task.
///
/// # Safety
/// `task` is a live task of the game's cull for groups of kind `G`, `game` is its function, and no other task appends
/// to that kind's list meanwhile: the game makes one task per kind and view.
unsafe fn run<G: Group>(
    task: *const Task,
    game: TaskFn,
    mode: LeverMode,
    counters: &PartCullCounters,
) {
    if mode == LeverMode::Off {
        // SAFETY: the caller's contract.
        return unsafe { game(task) };
    }
    // SAFETY: the caller's contract. The job and all it points at live until the task ends.
    let (job, found) = unsafe { (&(*task).job, G::found(&*(*task).job.views)) };
    let mut tested = 0;
    let mut seen = 0;
    if mode == LeverMode::On {
        // SAFETY: as above.
        unsafe {
            cull::<G>(job, &mut tested, |parts| {
                seen += parts.len() as u64;
                found.append(parts);
            });
        }
    } else {
        let before = found.len.load(Ordering::Relaxed);
        // SAFETY: the caller's contract.
        unsafe { game(task) };
        let mut ours = Vec::new();
        // SAFETY: as above. The game's function changes only the list, and nobody else appends to it.
        let games = unsafe {
            cull::<G>(job, &mut tested, |parts| ours.extend_from_slice(parts));
            found.since(before)
        };
        seen = ours.len() as u64;
        // The game counts the parts that did not fit in the list but does not store them.
        ours.truncate(found.room.saturating_sub(before) as usize);
        let same = ours == games;
        if same {
            counters.equal.bump();
        } else {
            counters.differed.bump();
        }
    }
    counters.tasks.bump();
    counters.tested.add(tested);
    counters.seen.add(seen);
}

// Walks the job's groups as the game does and passes the visible parts to `hand_over` in order, a batch at a time.
//
// # Safety
// `job` and all it points at are the game's, live and unchanged except for the lists.
unsafe fn cull<G: Group>(job: &Job, tested: &mut u64, mut hand_over: impl FnMut(&[G::Part])) {
    // SAFETY: the caller's contract.
    let (renderer, in_sight, views) =
        unsafe { (&**job.renderer, (*job.in_sight).entries(), &*job.views) };
    let (held, groups) = G::of(renderer);
    if held == 0 {
        return;
    }
    let mut batch = [G::name(0, 0, 0); BATCH];
    let mut filled = 0;
    for (entry, &group) in in_sight.iter().enumerate() {
        // SAFETY: the list holds indices into the renderer's groups.
        let (parts, spheres, bounds) = unsafe { (*groups.add(group as usize)).parts() };
        if parts == 0 {
            continue;
        }
        *tested += u64::from(parts);
        // SAFETY: a group has a sphere and a box for each part, and each entry has its own view.
        let (planes, spheres, bounds) = unsafe {
            (
                &(*views.views.add(entry)).planes,
                slice::from_raw_parts(spheres, parts as usize),
                slice::from_raw_parts(bounds, parts as usize),
            )
        };
        sight::passing(planes, spheres, bounds, |part| {
            batch[filled] = G::name(part, group, entry as u32);
            filled += 1;
            if filled == BATCH {
                hand_over(&batch);
                filled = 0;
            }
        });
    }
    if filled > 0 {
        hand_over(&batch[..filled]);
    }
}
