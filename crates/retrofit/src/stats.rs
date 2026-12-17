//! Counters the hooks bump. Hooks never log: the writer thread in `log` turns the counters into lines.
//!
//! Each call bumps its counters with relaxed atomics and a snapshot reads them one by one, so a line can miss the
//! calls still in flight when it was taken; the next line counts them.

mod body;
mod body_index;
mod counter;
mod full;
mod hold;
mod level;
mod lua;
mod manifolds;
mod solver;
mod split;
mod stack;
mod tree_pairs;
mod trigger_contacts;
mod trigger_pairs;

pub use body::{BODY, BodyCounters};
pub use body_index::{BODY_INDEX, BodyIndexCounters};
pub use counter::Counter;
pub use full::{FULL, FullCounters};
pub use hold::{HOLD, HoldCounters, HoldSnapshot};
pub use level::{LEVEL, LevelCounters, LevelSnapshot};
pub use lua::{LUA_JIT, LuaSnapshot};
pub use manifolds::{MANIFOLDS, ManifoldCounters};
pub use solver::{SOLVER, SolverCounters, mxcsr_line};
pub use split::{SPLIT, SplitCounters};
pub use stack::{Levers, StackSnapshot, stack_snapshot};
pub use tree_pairs::{TREE_PAIRS, TreePairCounters};
pub use trigger_contacts::{TRIGGER_CONTACTS, TriggerContactCounters};
pub use trigger_pairs::{TRIGGER_PAIRS, TriggerPairCounters};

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
