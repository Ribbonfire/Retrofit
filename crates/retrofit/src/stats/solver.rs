//! The solveMLCP hook's counters.

use std::fmt::Write;
use std::sync::atomic::{AtomicU32, Ordering};

use retrofit_mlcp::SolveError;

use super::counter::{Counted, Counter, Kinds};
use crate::game::bullet::LayoutError;

const LAYOUT_ERRORS: usize = LayoutError::ALL.len();
const SOLVE_FAILURES: [&str; 5] = [
    "not positive definite",
    "no convergence",
    "not finite",
    "no memory",
    "size mismatch",
];
// MXCSR's control bits (masks, rounding, flush to zero, denormals are zero) as Windows sets them for a new thread.
// The low six bits are sticky exception flags.
const MXCSR_DEFAULT_CONTROL: u32 = 0x1f80;
const MXCSR_CONTROL_BITS: u32 = 0xffc0;

/// One counter per way a solve can fail.
pub struct SolveFailures(Kinds<{ SOLVE_FAILURES.len() }>);

impl SolveFailures {
    pub(super) const fn new() -> Self {
        Self(Kinds::new())
    }

    // The match is exhaustive, so a new variant will not compile. SOLVE_FAILURES lists the labels in index order.
    pub fn of(&self, error: SolveError) -> &Counter {
        match error {
            SolveError::NotPositive => &self.0.0[0],
            SolveError::NoConvergence => &self.0.0[1],
            SolveError::NonFinite => &self.0.0[2],
            SolveError::NoMemory { .. } => &self.0.0[3],
            SolveError::SizeMismatch { .. } => &self.0.0[4],
        }
    }
}

impl Counted for SolveFailures {
    type Read = SolveFailureCounts;

    fn read(&self) -> SolveFailureCounts {
        SolveFailureCounts(self.0.read())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SolveFailureCounts([u64; SOLVE_FAILURES.len()]);

impl SolveFailureCounts {
    pub(super) fn total(&self) -> u64 {
        self.0.iter().sum()
    }

    pub(super) fn named(&self) -> impl Iterator<Item = (String, u64)> + '_ {
        SOLVE_FAILURES
            .iter()
            .zip(&self.0)
            .map(|(name, &count)| ((*name).to_owned(), count))
    }
}

/// What happened to each solveMLCP call after the hook went in. In safe mode a call ends in `answered`, or in a
/// refusal, a panic or a skip, after which the game's solver answers it (`game_true_after` or `game_false_after`).
/// In verify mode the game's solver answers first (`game_failed` counts the calls it failed), and each call then ends
/// in `matched`, `mismatched`, `game_not_finite`, `solved_where_game_failed`, a refusal, a panic or a skip.
pub struct SolverCounters {
    pub answered: Counter,
    pub matched: Counter,
    pub mismatched: Counter,
    /// The game's solver answered with a value that is not finite, so the answers were not compared.
    pub game_not_finite: Counter,
    pub solved_where_game_failed: Counter,
    pub game_failed: Counter,
    pub game_true_after: Counter,
    pub game_false_after: Counter,
    /// The call starts from an x the game's solver never accepts (`bullet::accepts_start`).
    pub over_limit: Counter,
    layout: Kinds<LAYOUT_ERRORS>,
    pub bad_dependency: Counter,
    pub solve_failed: SolveFailures,
    /// The thread's solver was in use (a call re-entered the hook) or already gone (the thread was exiting).
    pub unavailable: Counter,
    pub panicked: Counter,
    /// Calls made after a panic or the kill switch turned our solver off, or while the player had the speed-ups off.
    /// The game's solver answered them alone.
    pub skipped_while_off: Counter,
    // The first calling thread's MXCSR, or 0 until a call has noted one. A live MXCSR is never 0: its mask bits stay
    // set unless the game unmasks every floating-point exception.
    mxcsr: AtomicU32,
}

pub static SOLVER: SolverCounters = SolverCounters::new();

impl SolverCounters {
    pub const fn new() -> Self {
        Self {
            answered: Counter::new(),
            matched: Counter::new(),
            mismatched: Counter::new(),
            game_not_finite: Counter::new(),
            solved_where_game_failed: Counter::new(),
            game_failed: Counter::new(),
            game_true_after: Counter::new(),
            game_false_after: Counter::new(),
            over_limit: Counter::new(),
            layout: Kinds::new(),
            bad_dependency: Counter::new(),
            solve_failed: SolveFailures::new(),
            unavailable: Counter::new(),
            panicked: Counter::new(),
            skipped_while_off: Counter::new(),
            mxcsr: AtomicU32::new(0),
        }
    }

    // The match is exhaustive, so a new variant will not compile.
    pub fn layout(&self, error: LayoutError) -> &Counter {
        match error {
            LayoutError::NullArgument => &self.layout.0[0],
            LayoutError::NoRows => &self.layout.0[1],
            LayoutError::NotSquare => &self.layout.0[2],
            LayoutError::StorageSize => &self.layout.0[3],
            LayoutError::VectorSize => &self.layout.0[4],
            LayoutError::NullData => &self.layout.0[5],
            LayoutError::Misaligned => &self.layout.0[6],
            LayoutError::Overlap => &self.layout.0[7],
        }
    }

    /// Stores the MXCSR that `read` returns, unless a call already noted one.
    pub fn note_mxcsr(&self, read: impl FnOnce() -> u32) {
        if self.mxcsr.load(Ordering::Relaxed) == 0 {
            self.mxcsr.store(read(), Ordering::Relaxed);
        }
    }

    pub fn mxcsr(&self) -> Option<u32> {
        Some(self.mxcsr.load(Ordering::Relaxed)).filter(|&value| value != 0)
    }

    pub fn snapshot(&self) -> SolverSnapshot {
        SolverSnapshot {
            answered: self.answered.get(),
            matched: self.matched.get(),
            mismatched: self.mismatched.get(),
            game_not_finite: self.game_not_finite.get(),
            solved_where_game_failed: self.solved_where_game_failed.get(),
            game_failed: self.game_failed.get(),
            game_true_after: self.game_true_after.get(),
            game_false_after: self.game_false_after.get(),
            over_limit: self.over_limit.get(),
            layout: self.layout.read(),
            bad_dependency: self.bad_dependency.get(),
            solve_failed: self.solve_failed.read(),
            unavailable: self.unavailable.get(),
            panicked: self.panicked.get(),
            skipped_while_off: self.skipped_while_off.get(),
        }
    }
}

/// The log line for the MXCSR the first physics thread called with.
pub fn mxcsr_line(mxcsr: u32) -> String {
    let control = mxcsr & MXCSR_CONTROL_BITS;
    if control == MXCSR_DEFAULT_CONTROL {
        format!(
            "solver: the physics thread's MXCSR is {mxcsr:#06x}, the default controls (exceptions masked, round to \
             nearest, no flush to zero)"
        )
    } else {
        format!(
            "solver: the physics thread's MXCSR is {mxcsr:#06x}; its controls {control:#06x} are not the default \
             {MXCSR_DEFAULT_CONTROL:#06x}, so the solver may round differently than tested or fault on an unmasked exception"
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SolverSnapshot {
    answered: u64,
    matched: u64,
    mismatched: u64,
    game_not_finite: u64,
    solved_where_game_failed: u64,
    game_failed: u64,
    game_true_after: u64,
    game_false_after: u64,
    over_limit: u64,
    layout: [u64; LAYOUT_ERRORS],
    bad_dependency: u64,
    solve_failed: SolveFailureCounts,
    unavailable: u64,
    panicked: u64,
    skipped_while_off: u64,
}

impl SolverSnapshot {
    fn refused(&self) -> u64 {
        self.over_limit
            + self.layout.iter().sum::<u64>()
            + self.bad_dependency
            + self.solve_failed.total()
            + self.unavailable
    }

    /// The calls that took the safe path: answered by our solver, or passed to the game's.
    pub(super) fn safe_calls(&self) -> u64 {
        self.answered + self.passed()
    }

    fn passed(&self) -> u64 {
        self.refused() + self.panicked + self.skipped_while_off
    }

    pub(super) fn answered(&self) -> u64 {
        self.answered
    }

    /// How the game's solver answered the calls ours passed to it, as (true, false).
    pub(super) fn game_after(&self) -> (u64, u64) {
        (self.game_true_after, self.game_false_after)
    }

    pub(super) fn safe_line(&self) -> String {
        let passed = self.passed();
        let calls = self.safe_calls();
        format!(
            "solver safe: {calls} calls, {} answered by ours ({}), {passed} by the game's solver ({} true, {} \
             false){}",
            self.answered,
            percent(self.answered, calls),
            self.game_true_after,
            self.game_false_after,
            self.reasons("; not ours: ")
        )
    }

    pub(super) fn verify_line(&self) -> String {
        let calls = self.matched
            + self.mismatched
            + self.game_not_finite
            + self.solved_where_game_failed
            + self.refused()
            + self.panicked
            + self.skipped_while_off;
        let game_answered = calls.saturating_sub(self.game_failed);
        format!(
            "solver verify: {calls} calls, the game's solver answered {game_answered} and failed {}; ours matched {} \
             of its answers ({}), mismatched {}, solved {} of its failures{}",
            self.game_failed,
            self.matched,
            percent(self.matched, game_answered),
            self.mismatched,
            self.solved_where_game_failed,
            self.reasons("; not compared: ")
        )
    }

    /// Every refusal reason, panic and skip with a non-zero count, after `lead`; empty when there are none.
    pub(super) fn reasons(&self, lead: &str) -> String {
        let mut reasons = vec![
            (
                "the game's answer not finite".to_owned(),
                self.game_not_finite,
            ),
            ("a start past the game's limit".to_owned(), self.over_limit),
        ];
        for (error, &count) in LayoutError::ALL.iter().zip(&self.layout) {
            reasons.push((error.to_string(), count));
        }
        reasons.push((
            "a limit dependency past the last row".to_owned(),
            self.bad_dependency,
        ));
        reasons.extend(self.solve_failed.named());
        reasons.push((
            "the thread's solver unavailable".to_owned(),
            self.unavailable,
        ));
        reasons.push(("panicked".to_owned(), self.panicked));
        reasons.push(("skipped while off".to_owned(), self.skipped_while_off));
        counted(lead, reasons)
    }
}

/// `lead` followed by each non-zero count as "name count, name count"; empty when every count is 0.
pub(super) fn counted(lead: &str, counts: impl IntoIterator<Item = (String, u64)>) -> String {
    let mut text = String::new();
    for (name, count) in counts.into_iter().filter(|&(_, count)| count > 0) {
        text.push_str(if text.is_empty() { lead } else { ", " });
        let _ = write!(text, "{name} {count}");
    }
    text
}

pub(super) fn percent(part: u64, whole: u64) -> String {
    if whole == 0 {
        "-".to_owned()
    } else {
        format!("{:.3} %", part as f64 * 100.0 / whole as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_layout_error_is_counted_under_its_own_text() {
        for &error in &LayoutError::ALL {
            let counters = SolverCounters::new();
            counters.layout(error).bump();
            let line = counters.snapshot().safe_line();
            assert!(line.ends_with(&format!("; not ours: {error} 1")), "{line}");
        }
    }

    #[test]
    fn each_solve_failure_is_counted_under_its_own_label() {
        let failures = [
            (SolveError::NotPositive, "not positive definite"),
            (SolveError::NoConvergence, "no convergence"),
            (SolveError::NonFinite, "not finite"),
            (SolveError::NoMemory { n: 1 }, "no memory"),
            (
                SolveError::SizeMismatch {
                    matrix: 1,
                    problem: 2,
                    answer: 3,
                },
                "size mismatch",
            ),
        ];
        for (error, label) in failures {
            let counters = SolverCounters::new();
            counters.solve_failed.of(error).bump();
            let line = counters.snapshot().safe_line();
            assert!(line.ends_with(&format!("; not ours: {label} 1")), "{line}");
        }
    }

    #[test]
    fn counters_sit_on_lines_of_their_own() {
        assert_eq!(align_of::<Counter>(), 64);
        assert_eq!(size_of::<Counter>(), 64);
    }

    #[test]
    fn the_safe_line_adds_up_the_calls_and_names_only_what_happened() {
        let counters = SolverCounters::new();
        for _ in 0..996 {
            counters.answered.bump();
        }
        counters.over_limit.bump();
        counters.layout(LayoutError::NotSquare).bump();
        counters.solve_failed.of(SolveError::NotPositive).bump();
        counters.panicked.bump();
        for _ in 0..3 {
            counters.game_true_after.bump();
        }
        counters.game_false_after.bump();
        assert_eq!(
            counters.snapshot().safe_line(),
            "solver safe: 1000 calls, 996 answered by ours (99.600 %), 4 by the game's solver (3 true, 1 false); \
             not ours: a start past the game's limit 1, A is not square 1, not positive definite 1, panicked 1"
        );
    }

    #[test]
    fn the_verify_line_counts_the_games_answers_apart_from_its_failures() {
        let counters = SolverCounters::new();
        for _ in 0..999 {
            counters.matched.bump();
        }
        counters.mismatched.bump();
        for _ in 0..3 {
            counters.game_failed.bump();
        }
        counters.solved_where_game_failed.bump();
        counters.over_limit.bump();
        counters.solve_failed.of(SolveError::NoConvergence).bump();
        counters.game_not_finite.bump();
        assert_eq!(
            counters.snapshot().verify_line(),
            "solver verify: 1004 calls, the game's solver answered 1001 and failed 3; ours matched 999 of its \
             answers (99.800 %), mismatched 1, solved 1 of its failures; not compared: the game's answer not finite \
             1, a start past the game's limit 1, no convergence 1"
        );
    }

    #[test]
    fn a_line_before_any_call_has_no_share() {
        assert_eq!(
            SolverSnapshot::default().safe_line(),
            "solver safe: 0 calls, 0 answered by ours (-), 0 by the game's solver (0 true, 0 false)"
        );
    }

    #[test]
    fn the_first_mxcsr_noted_is_kept() {
        let counters = SolverCounters::new();
        assert_eq!(counters.mxcsr(), None);
        counters.note_mxcsr(|| 0x1fa0);
        counters.note_mxcsr(|| unreachable!("a second call reads nothing"));
        assert_eq!(counters.mxcsr(), Some(0x1fa0));
    }

    #[test]
    fn the_mxcsr_line_tells_default_controls_from_changed_ones() {
        // 0x1fa0: the default controls with the precision flag raised.
        assert_eq!(
            mxcsr_line(0x1fa0),
            "solver: the physics thread's MXCSR is 0x1fa0, the default controls (exceptions masked, round to \
             nearest, no flush to zero)"
        );
        // 0x9f80: flush to zero on.
        assert_eq!(
            mxcsr_line(0x9f80),
            "solver: the physics thread's MXCSR is 0x9f80; its controls 0x9f80 are not the default 0x1f80, so the solver \
             may round differently than tested or fault on an unmasked exception"
        );
    }
}
