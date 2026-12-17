//! Full mode's counters: what the formation site decided, what the copy of A's lower triangle did, and how each
//! solveMLCP call on an unformed A ended. Calls on a formed A take the safe path and are counted in `SOLVER`.

use std::sync::OnceLock;

use super::counter::{Counter, Kinds, counters};
use super::solver::{SolveFailures, SolverSnapshot, counted, percent};
use crate::game::bullet::mlcp_solver::PartsError;
use crate::hooks::optimization::jform_locate::LocateError;
use crate::hooks::optimization::unformed::CAPACITY;

const PARTS_ERRORS: usize = PartsError::ALL.len();
// The other LocateError kinds, after the PartsError ones, in the order `FullCounters::located` counts them.
const LOCATE_LABELS: [&str; 6] = [
    "rows per contact neither 1 nor 3",
    "a block's ofs entry not its first row",
    "a joint block without a row count",
    "a row without a constraint",
    "a body outside the pool",
    "an inconsistent J-form",
];
const LOCATE_KINDS: usize = PARTS_ERRORS + LOCATE_LABELS.len();

counters! {
    FullCounters, FullSnapshot {
        /// Formations skipped: A left unformed and recorded for its solveMLCP call.
        pub skipped: Counter,
        /// Formed because skipping was off (after a call no path could answer, or with our solver off after a panic
        /// or the kill switch), or because the player had the speed-ups off.
        pub formed_off: Counter,
        /// Formed because the call would not reach our detour: a different solver class, or another hook in the slot.
        pub formed_not_ours: Counter,
        pub formed_no_settings: Counter,
        pub formed_split_impulse: Counter,
        locate: Kinds<LOCATE_KINDS>,
        first_locate: OnceLock<LocateError>,
        pub formed_table_full: Counter,
        /// The thread's block buffer was gone (the thread was exiting).
        pub formed_unavailable: Counter,
        pub decide_panicked: Counter,
        /// An unformed A recorded again before any solveMLCP call took it: a skipped formation whose call never came.
        pub stale: Counter,

        pub copy_skipped: Counter,
        pub copy_done: Counter,

        pub j_answered: Counter,
        /// The J-form solve failed; A was rebuilt for the game's solver.
        pub j_failed: SolveFailures,
        /// A limit dependency past the last row; A was rebuilt for the game's solver.
        pub j_bad_dependency: Counter,
        pub rebuilt_true: Counter,
        pub rebuilt_false: Counter,
        /// The call starts past the game's limit: answered false, as the game's solver answers it.
        pub over_limit: Counter,

        // Unanswered: returned false with no solver's answer behind it.
        pub layout: Counter,
        /// The J-form found at the formation site was not found again at the call.
        pub relocate_failed: Counter,
        /// The J-form disagrees with the call: a different solver object, row count or diagonal.
        pub check_failed: Counter,
        pub rebuild_failed: Counter,
        pub unavailable: Counter,
        pub panicked: Counter,
        /// The call came after our solver was switched off by a panic or the kill switch.
        pub off: Counter,
    }
}

pub static FULL: FullCounters = FullCounters::new();

impl FullCounters {
    /// Asserts that the counters moved exactly as `expected` moves them on a fresh set, and no others.
    #[cfg(test)]
    #[track_caller]
    pub fn assert_counted(&self, expected: impl FnOnce(&Self)) {
        let wanted = Self::new();
        expected(&wanted);
        assert_eq!(self.snapshot(), wanted.snapshot());
    }

    /// Counts a formation whose J-form was not located, keeping the session's first such error whole.
    pub fn located(&self, error: LocateError) {
        let _ = self.first_locate.set(error);
        // Literal indices, as in `SolveFailures::of`; the labels follow PartsError::ALL, then LOCATE_LABELS.
        let counter = match error {
            LocateError::Parts(PartsError::NullSolver) => &self.locate.0[0],
            LocateError::Parts(PartsError::NoRows) => &self.locate.0[1],
            LocateError::Parts(PartsError::MatrixShape) => &self.locate.0[2],
            LocateError::Parts(PartsError::VectorSize) => &self.locate.0[3],
            LocateError::Parts(PartsError::JShape) => &self.locate.0[4],
            LocateError::Parts(PartsError::NullData) => &self.locate.0[5],
            LocateError::Parts(PartsError::Misaligned) => &self.locate.0[6],
            LocateError::Parts(PartsError::NoBodies) => &self.locate.0[7],
            LocateError::ContactRows(_) => &self.locate.0[8],
            LocateError::BlockStart { .. } => &self.locate.0[9],
            LocateError::BlockRows { .. } => &self.locate.0[10],
            LocateError::NullRow { .. } => &self.locate.0[11],
            LocateError::BodyId { .. } => &self.locate.0[12],
            LocateError::Form(_) => &self.locate.0[13],
        };
        counter.bump();
    }
}

impl FullSnapshot {
    fn unanswered(&self) -> [(String, u64); 7] {
        [
            ("an invalid layout".to_owned(), self.layout),
            (
                "the J-form not found again".to_owned(),
                self.relocate_failed,
            ),
            (
                "the J-form disagreeing with the call".to_owned(),
                self.check_failed,
            ),
            ("A not rebuilt".to_owned(), self.rebuild_failed),
            (
                "the thread's solver unavailable".to_owned(),
                self.unavailable,
            ),
            ("panicked".to_owned(), self.panicked),
            ("ours off".to_owned(), self.off),
        ]
    }

    fn formed(&self) -> Vec<(String, u64)> {
        let mut formed = vec![
            ("skipping off".to_owned(), self.formed_off),
            (
                "the call not reaching ours".to_owned(),
                self.formed_not_ours,
            ),
            ("infoGlobal unreadable".to_owned(), self.formed_no_settings),
            ("split impulse".to_owned(), self.formed_split_impulse),
        ];
        let labels = PartsError::ALL
            .iter()
            .map(PartsError::to_string)
            .chain(LOCATE_LABELS.iter().map(|&label| label.to_owned()));
        formed.extend(labels.zip(self.locate));
        formed.extend([
            ("the table full".to_owned(), self.formed_table_full),
            (
                "the thread's buffer unavailable".to_owned(),
                self.formed_unavailable,
            ),
            ("the decision panicked".to_owned(), self.decide_panicked),
        ]);
        formed
    }
}

/// The full-mode stats line, built from the safe path's counters (calls on a formed A), full mode's own, and the
/// unformed-table slots held when the line was taken: matrices between their skipped formation and its call, plus any
/// whose call never came.
pub(super) fn line(solver: &SolverSnapshot, full: &FullSnapshot, held: usize) -> String {
    let unanswered = full.unanswered();
    let unanswered_calls: u64 = unanswered.iter().map(|(_, count)| count).sum();
    let rebuilt = full.rebuilt_true + full.rebuilt_false;
    let (game_true, game_false) = solver.game_after();
    let (game_true, game_false) = (
        game_true + full.rebuilt_true,
        game_false + full.rebuilt_false,
    );
    let calls =
        full.j_answered + rebuilt + full.over_limit + unanswered_calls + solver.safe_calls();

    let formed = full.formed();
    let formed_calls: u64 = formed.iter().map(|(_, count)| count).sum();
    let formations = full.skipped + formed_calls;
    let first_refusal = full
        .first_locate
        .map_or_else(String::new, |error| format!("; first refusal: {error}"));

    let mut rebuilt_for = full.j_failed.named().collect::<Vec<_>>();
    rebuilt_for.push((
        "a limit dependency past the last row".to_owned(),
        full.j_bad_dependency,
    ));
    format!(
        "solver full: {calls} calls, {} answered from the J-form ({}), {} by ours on a formed A, {} by the game's \
         solver ({game_true} true, {game_false} false), {unanswered_calls} unanswered ({}){}{}{}{}; formation: \
         {formations} reached, {} skipped ({}){}{first_refusal}{}; copy: {} skipped, {} done; table: {held} of \
         {CAPACITY} slots held",
        full.j_answered,
        percent(full.j_answered, calls),
        solver.answered(),
        game_true + game_false,
        percent(unanswered_calls, calls),
        counted("; rebuilt for the game's solver after: ", rebuilt_for),
        counted(
            "; false as the game's solver answers: ",
            [("a start past its limit".to_owned(), full.over_limit)]
        ),
        counted("; unanswered: ", unanswered),
        solver.reasons("; on a formed A, not ours: "),
        full.skipped,
        percent(full.skipped, formations),
        counted(", formed: ", formed),
        counted(
            "; ",
            [(
                "skipped formations whose call never came".to_owned(),
                full.stale
            )]
        ),
        full.copy_skipped,
        full.copy_done,
    )
}

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;

    use retrofit_mlcp::{JFormError, SolveError};

    use super::*;
    use crate::game::bullet::LayoutError;
    use crate::stats::SolverCounters;

    fn bump(counter: &Counter, times: u64) {
        for _ in 0..times {
            counter.bump();
        }
    }

    #[test]
    fn a_clean_session_reads_as_calls_answered_from_the_j_form_and_formations_skipped() {
        let (solver, full) = (SolverCounters::new(), FullCounters::new());
        bump(&full.j_answered, 9_990);
        bump(&solver.answered, 10);
        bump(&full.skipped, 9_990);
        bump(&full.formed_split_impulse, 10);
        bump(&full.copy_skipped, 9_990);
        bump(&full.copy_done, 10);
        assert_eq!(
            line(&solver.snapshot(), &full.snapshot(), 3),
            "solver full: 10000 calls, 9990 answered from the J-form (99.900 %), 10 by ours on a formed A, 0 by the \
             game's solver (0 true, 0 false), 0 unanswered (0.000 %); formation: 10000 reached, 9990 skipped \
             (99.900 %), formed: split impulse 10; copy: 9990 skipped, 10 done; table: 3 of 256 slots held"
        );
    }

    #[test]
    fn every_way_a_call_ends_adds_to_the_calls_and_says_why() {
        let (solver, full) = (SolverCounters::new(), FullCounters::new());
        bump(&full.j_answered, 90);
        full.j_failed.of(SolveError::NotPositive).bump();
        full.j_bad_dependency.bump();
        bump(&full.rebuilt_true, 2);
        full.over_limit.bump();
        full.check_failed.bump();
        full.off.bump();
        bump(&solver.answered, 3);
        solver.layout(LayoutError::NotSquare).bump();
        solver.game_false_after.bump();
        full.skipped.bump();
        assert_eq!(
            line(&solver.snapshot(), &full.snapshot(), 0),
            "solver full: 99 calls, 90 answered from the J-form (90.909 %), 3 by ours on a formed A, 3 by the game's \
             solver (2 true, 1 false), 2 unanswered (2.020 %); rebuilt for the game's solver after: not positive \
             definite 1, a limit dependency past the last row 1; false as the game's solver answers: a start past \
             its limit 1; unanswered: the J-form disagreeing with the call 1, ours off 1; on a formed \
             A, not ours: A is not square 1; formation: 1 reached, 1 skipped (100.000 %); copy: 0 skipped, 0 done; \
             table: 0 of 256 slots held"
        );
    }

    #[test]
    fn each_locate_error_is_counted_under_its_own_label_and_the_first_is_kept() {
        let errors = PartsError::ALL.map(LocateError::Parts).into_iter().chain([
            LocateError::ContactRows(2),
            LocateError::BlockStart { block: 1 },
            LocateError::BlockRows { block: 1 },
            LocateError::NullRow { row: 2 },
            LocateError::BodyId { block: 2 },
            LocateError::Form(JFormError::EmptyBlock { block: 0 }),
        ]);
        let labels = PartsError::ALL
            .iter()
            .map(PartsError::to_string)
            .chain(LOCATE_LABELS.iter().map(|&label| label.to_owned()));
        // Each error, then a second one of the kind counted at PARTS_ERRORS (rows per contact).
        let contact = "rows per contact neither 1 nor 3";
        for (kind, (error, label)) in errors.zip(labels).enumerate() {
            let full = FullCounters::new();
            full.located(error);
            full.located(LocateError::ContactRows(7));
            let text = line(&SolverSnapshot::default(), &full.snapshot(), 0);
            let counts = match kind.cmp(&PARTS_ERRORS) {
                Ordering::Less => format!("{label} 1, {contact} 1"),
                Ordering::Equal => format!("{contact} 2"),
                Ordering::Greater => format!("{contact} 1, {label} 1"),
            };
            let expected = format!(", formed: {counts}; first refusal: {error}; copy");
            assert!(text.contains(&expected), "{text}");
        }
    }

    #[test]
    fn stale_records_get_a_clause_of_their_own_after_the_first_refusal() {
        let full = FullCounters::new();
        full.skipped.bump();
        full.formed_table_full.bump();
        full.formed_not_ours.bump();
        full.located(LocateError::ContactRows(7));
        full.stale.bump();
        let first = LocateError::ContactRows(7);
        let text = line(&SolverSnapshot::default(), &full.snapshot(), 1);
        let expected = format!(
            "formation: 4 reached, 1 skipped (25.000 %), formed: the call not reaching ours 1, rows per contact \
             neither 1 nor 3 1, the table full 1; first refusal: {first}; skipped formations whose call never came \
             1; copy: 0 skipped, 0 done; table: 1 of 256 slots held"
        );
        assert!(text.ends_with(&expected), "{text}");
    }
}
