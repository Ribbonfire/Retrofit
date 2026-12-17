//! Writes `retrofit.log` in `DLLModules\Retrofit`, one session per file, and keeps the previous session's file as
//! `retrofit.prev.log`. A writer thread adds a stats line whenever the counters change.
//!
//! Logging fails silently: a log that cannot be written must not take the game down with it.

use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use retrofit_update::log_time;

use crate::config::{HoldMode, SolverMode};
use crate::hooks::physics_level;
use crate::{crash, stats};

const FILE_NAME: &str = retrofit_update::layout::LOG_FILE;
const PREVIOUS_FILE_NAME: &str = retrofit_update::layout::PREVIOUS_LOG_FILE;
const STATS_PERIOD: Duration = Duration::from_secs(5);

static LOG: Mutex<Option<File>> = Mutex::new(None);

/// Starts this session's log in `dir`, keeping the previous session's file beside it.
pub fn open(dir: &Path) {
    let path = dir.join(FILE_NAME);
    // The first session has no previous log; any other failure only costs the previous session's file.
    let _ = std::fs::rename(&path, dir.join(PREVIOUS_FILE_NAME));
    if let Ok(file) = File::create(&path) {
        *LOG.lock().unwrap_or_else(PoisonError::into_inner) = Some(file);
    }
}

pub fn line(text: &str) {
    #[cfg(test)]
    capture::record(text);
    // One write per line, so a process that dies mid-line leaves no torn line behind.
    let line = format!("{} {text}\n", log_time::now());
    let mut log = LOG.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(file) = log.as_mut() {
        let _ = file.write_all(line.as_bytes());
    }
}

/// Starts the thread that writes a stats line every few seconds when something changed. `solver` is the solveMLCP
/// hook's mode if that hook is installed, `hold` likewise for the motor hold, `levers` the installed stack levers,
/// and `level` whether the physics level's stubs are installed. DllMain may call this: the thread starts running
/// once the loader lock is released, and nothing waits for it.
pub fn spawn_stats_writer(
    solver: Option<SolverMode>,
    hold: Option<HoldMode>,
    levers: stats::Levers,
    level: bool,
) {
    let spawned = std::thread::Builder::new()
        .name("retrofit stats".into())
        .spawn(move || write_stats(solver, hold, levers, level));
    if let Err(error) = spawned {
        line(&format!(
            "the stats thread did not start ({error}): no stats lines this session"
        ));
    }
}

fn write_stats(
    solver: Option<SolverMode>,
    hold: Option<HoldMode>,
    levers: stats::Levers,
    level: bool,
) {
    let mut lua_written = stats::LuaSnapshot::default();
    let mut solver_written = stats::SolverStats::default();
    let mut hold_written = stats::HoldSnapshot::default();
    let mut stack_written = stats::StackSnapshot::default();
    // The install line already logged the starting level, so a line follows only once a step hangs or the level is
    // switched.
    let mut level_written = level_snapshot();
    let mut mxcsr_written = false;
    let mut panic_written = false;
    loop {
        std::thread::sleep(STATS_PERIOD);
        if !panic_written && let Some(panic) = crash::first_panic() {
            line(&format!(
                "Retrofit's code panicked: {panic}; what it was doing is left to the game"
            ));
            panic_written = true;
        }
        let lua = stats::LUA_JIT.snapshot();
        if lua != lua_written {
            line(&lua.line());
            lua_written = lua;
        }
        if let Some(mode) = solver {
            if !mxcsr_written && let Some(mxcsr) = stats::SOLVER.mxcsr() {
                line(&stats::mxcsr_line(mxcsr));
                mxcsr_written = true;
            }
            let now = stats::solver_stats();
            if now != solver_written {
                line(&now.line(mode));
                solver_written = now;
            }
        }
        if let Some(mode) = hold {
            let now = stats::HOLD.snapshot();
            if now != hold_written {
                line(&now.line(mode));
                hold_written = now;
            }
        }
        if levers.any() {
            let now = stats::stack_snapshot();
            if now != stack_written {
                line(&now.line(levers));
                stack_written = now;
            }
        }
        if level {
            let now = level_snapshot();
            if now != level_written {
                line(&now.line());
                level_written = now;
            }
        }
    }
}

fn level_snapshot() -> stats::LevelSnapshot {
    stats::LEVEL.snapshot(physics_level::is_kept())
}

/// Captures what a test's thread logs, so the test can read the lines it caused. Each test runs on its own thread,
/// so one test never sees another's lines.
#[cfg(test)]
pub mod capture {
    use std::cell::RefCell;

    thread_local! {
        static LINES: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
    }

    pub(super) fn record(text: &str) {
        LINES.with_borrow_mut(|lines| {
            if let Some(lines) = lines {
                lines.push(text.to_owned());
            }
        });
    }

    /// Runs `body`, returning its result and the lines this thread logged meanwhile.
    pub fn lines<T>(body: impl FnOnce() -> T) -> (T, Vec<String>) {
        LINES.set(Some(Vec::new()));
        let result = body();
        (result, LINES.take().unwrap_or_default())
    }
}
