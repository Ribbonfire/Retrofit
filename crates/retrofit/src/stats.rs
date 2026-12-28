//! Counters the hooks bump. Hooks never log: the writer thread in `log` turns the counters into lines.
//!
//! Each call bumps its counters with relaxed atomics and a snapshot reads them one by one, so a line can miss the
//! calls still in flight when it was taken; the next line counts them.

mod body;
mod body_index;
mod buoyancy;
mod cell_search;
mod counter;
mod full;
mod hold;
mod ignored_touch;
mod impulse_queue;
mod level;
mod lift_aim;
mod lift_place;
mod light_place;
mod lua;
mod manifolds;
mod part_cull;
mod row_solve;
mod sensor_keep;
mod solver;
mod split;
mod stack;
mod texture_mark;
mod thruster_ray;
mod tree_insert;
mod tree_pairs;
mod trigger_contacts;
mod trigger_once;
mod trigger_pairs;
mod trigger_walk;
mod weld_aim;

pub use body::{BODY, BodyCounters};
pub use body_index::{BODY_INDEX, BodyIndexCounters};
pub use buoyancy::{BUOYANCY, BuoyancyCounters};
pub use cell_search::{CELL_SEARCH, CellSearchCounters};
pub use counter::Counter;
pub use full::{FULL, FullCounters};
pub use hold::{HOLD, HoldCounters, HoldSnapshot};
pub use ignored_touch::{IGNORED_TOUCH, IgnoredTouchCounters};
pub use impulse_queue::{IMPULSE_QUEUE, ImpulseQueueCounters};
pub use level::{LEVEL, LevelCounters, LevelSnapshot};
pub use lift_aim::{LIFT_AIM, LiftAimCounters};
pub use lift_place::{LIFT_PLACE, LiftPlaceCounters};
pub use light_place::{LIGHT_PLACE, LightPlaceCounters};
pub use lua::{LUA_JIT, LuaSnapshot};
pub use manifolds::{MANIFOLDS, ManifoldCounters};
pub use part_cull::{PART_CULL, PartCullCounters};
pub use row_solve::{ROW_SOLVE, RowSolveCounters};
pub use sensor_keep::{SENSOR_KEEP, SensorKeepCounters};
pub use solver::{SOLVER, SolverCounters, mxcsr_line};
pub use split::{SPLIT, SplitCounters};
pub use stack::{Levers, StackSnapshot, stack_snapshot};
pub use texture_mark::{TEXTURE_MARK, TextureMarkCounters};
pub use thruster_ray::{THRUSTER_RAY, ThrusterRayCounters};
pub use tree_insert::{TREE_INSERT, TreeInsertCounters};
pub use tree_pairs::{TREE_PAIRS, TreePairCounters};
pub use trigger_contacts::{TRIGGER_CONTACTS, TriggerContactCounters};
pub use trigger_once::{TRIGGER_ONCE, TriggerOnceCounters};
pub use trigger_pairs::{TRIGGER_PAIRS, TriggerPairCounters};
pub use trigger_walk::{TRIGGER_WALK, TriggerWalkCounters};
pub use weld_aim::{WELD_AIM, WeldAimCounters};

use crate::config::SolverMode;
use crate::hooks::optimization::unformed::UNFORMED;

/// Every counter of the solveMLCP hook and the code patches that serve it, and the unformed table's held slots, at
/// one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SolverStats {
    solver: solver::SolverSnapshot,
    full: full::FullSnapshot,
    unformed_held: usize,
}

pub fn solver_stats() -> SolverStats {
    SolverStats {
        solver: SOLVER.snapshot(),
        full: FULL.snapshot(),
        unformed_held: UNFORMED.held(),
    }
}

impl SolverStats {
    pub fn line(&self, mode: SolverMode) -> String {
        match mode {
            SolverMode::Safe => self.solver.safe_line(),
            SolverMode::Verify => self.solver.verify_line(),
            SolverMode::Full => full::line(&self.solver, &self.full, self.unformed_held),
        }
    }
}
