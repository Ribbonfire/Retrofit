//! Counters of the body-space solve on the J-form path: the calls it answered, why it handed the rest to the dense
//! path, and, in check mode, where its answers differ from the dense path's.

use retrofit_mlcp::{BodyFormError, BodySolveError};

use super::counter::{Counter, Largest, counters};
use super::solver::{SolveFailures, counted};
use crate::config::LeverMode;

counters! {
    BodyCounters, BodySnapshot {
        /// Calls the body-space solve answered: into the game's x (on), or beside the dense path (check).
        pub solved: Counter,
        /// Calls under the body path's size threshold, left to the dense path untried.
        pub small: Counter,
        /// Calls with no A in body space, by reason.
        size_mismatch: Counter,
        cfm_not_positive: Counter,
        not_finite: Counter,
        not_semi_definite: Counter,
        /// Calls whose body-space solve failed, by the active set's error.
        failed: SolveFailures,
        /// Check mode: calls whose two answers are equal bit for bit or not, and how many of the differing ones fall
        /// outside the tolerance verify mode holds our solver to against the game's. Both are exact solves of the
        /// same problem by different factorizations, so they differ by more than rounding only where the active set
        /// takes a different path.
        pub equal: Counter,
        pub differ: Counter,
        pub outside: Counter,
        /// The largest relative difference seen.
        largest: Largest,
        /// Check mode: the body path failed where the dense path solved, or answered where the dense path failed.
        pub lost: Counter,
        pub gained: Counter,
    }
}

pub static BODY: BodyCounters = BodyCounters::new();

impl BodyCounters {
    /// Counts a call the body-space solve handed on, under the reason in `error`.
    pub fn handed_on(&self, error: BodySolveError) {
        let counter = match error {
            BodySolveError::Form(BodyFormError::SizeMismatch { .. }) => &self.size_mismatch,
            BodySolveError::Form(BodyFormError::CfmNotPositive) => &self.cfm_not_positive,
            BodySolveError::Form(BodyFormError::NonFinite { .. }) => &self.not_finite,
            BodySolveError::Form(BodyFormError::NotSemiDefinite { .. }) => &self.not_semi_definite,
            BodySolveError::Solve(error) => self.failed.of(error),
        };
        counter.bump();
    }

    /// Counts a call whose body-space answer differs from the dense path's by `relative` (non-negative, infinite for
    /// a NaN); `inside` tells whether that is within the verify-mode tolerance.
    pub fn differed(&self, relative: f64, inside: bool) {
        self.differ.bump();
        if !inside {
            self.outside.bump();
        }
        self.largest.show(relative);
    }
}

impl BodySnapshot {
    pub(super) fn part(&self, mode: LeverMode) -> String {
        let no_form = [
            ("sizes apart".to_owned(), self.size_mismatch),
            ("a CFM not above 0".to_owned(), self.cfm_not_positive),
            ("rows not finite".to_owned(), self.not_finite),
            (
                "a mass matrix not semi-definite".to_owned(),
                self.not_semi_definite,
            ),
        ];
        let no_form_calls: u64 = no_form.iter().map(|(_, count)| count).sum();
        let failed_calls = self.failed.total();
        let calls = self.solved + self.small + no_form_calls + failed_calls;
        let mut text = format!(
            "body {}, {} of {calls} calls answered in body space; to the dense path: {} under the size threshold, \
             {no_form_calls} with no A in body space{}, {failed_calls} failed{}",
            mode.name(),
            self.solved,
            self.small,
            reasons(no_form),
            reasons(self.failed.named()),
        );
        if mode == LeverMode::Check {
            text.push_str(&format!(
                "; against the dense path: {} equal, {} differ (largest rel {:.1e}, {} outside the agreement bound), {} \
                 lost where the dense path solved, {} answered where the dense path failed",
                self.equal,
                self.differ,
                f64::from_bits(self.largest),
                self.outside,
                self.lost,
                self.gained
            ));
        }
        text
    }
}

// The non-zero counts in parentheses, or nothing when every count is zero.
fn reasons(counts: impl IntoIterator<Item = (String, u64)>) -> String {
    let text = counted("", counts);
    if text.is_empty() {
        text
    } else {
        format!(" ({text})")
    }
}

#[cfg(test)]
mod tests {
    use retrofit_mlcp::SolveError;

    use super::*;

    #[test]
    fn each_reason_a_call_is_handed_on_is_counted_under_its_own_name() {
        let counters = BodyCounters::new();
        counters.solved.add(40);
        counters.small.add(9);
        counters.handed_on(BodySolveError::Form(BodyFormError::SizeMismatch {
            form: 3,
            problem: 6,
        }));
        counters.handed_on(BodySolveError::Form(BodyFormError::CfmNotPositive));
        counters.handed_on(BodySolveError::Form(BodyFormError::NonFinite { body: 2 }));
        counters.handed_on(BodySolveError::Form(BodyFormError::NotSemiDefinite {
            body: 1,
        }));
        counters.handed_on(BodySolveError::Solve(SolveError::NoConvergence));
        counters.handed_on(BodySolveError::Solve(SolveError::NoConvergence));
        counters.handed_on(BodySolveError::Solve(SolveError::NotPositive));
        assert_eq!(
            counters.snapshot().part(LeverMode::On),
            "body on, 40 of 56 calls answered in body space; to the dense path: 9 under the size threshold, 4 with no A \
             in body space (sizes apart 1, a CFM not above 0 1, rows not finite 1, a mass matrix not semi-definite 1), \
             3 failed (not positive definite 1, no convergence 2)"
        );
    }

    #[test]
    fn a_part_with_nothing_handed_on_names_no_reasons() {
        let counters = BodyCounters::new();
        counters.solved.add(5);
        assert_eq!(
            counters.snapshot().part(LeverMode::On),
            "body on, 5 of 5 calls answered in body space; to the dense path: 0 under the size threshold, 0 with no A \
             in body space, 0 failed"
        );
    }

    #[test]
    fn check_mode_adds_the_comparison_with_the_largest_difference_and_the_calls_outside_the_criterion()
     {
        let counters = BodyCounters::new();
        counters.solved.add(4);
        counters.equal.add(2);
        counters.differed(3e-6, true);
        counters.differed(2e-3, false);
        counters.lost.bump();
        let part = counters.snapshot().part(LeverMode::Check);
        assert!(
            part.ends_with(
                "; against the dense path: 2 equal, 2 differ (largest rel 2.0e-3, 1 outside the agreement bound), 1 \
                 lost where the dense path solved, 0 answered where the dense path failed"
            ),
            "{part}"
        );
        assert!(part.starts_with("body check, 4 of 4 calls"), "{part}");
    }

    #[test]
    fn the_largest_difference_only_grows_and_an_infinite_one_is_kept() {
        let counters = BodyCounters::new();
        counters.differed(1e-4, true);
        counters.differed(1e-7, true);
        assert_eq!(f64::from_bits(counters.snapshot().largest), 1e-4);
        counters.differed(f64::INFINITY, false);
        counters.differed(0.5, false);
        assert_eq!(f64::from_bits(counters.snapshot().largest), f64::INFINITY);
        assert_eq!(counters.outside.get(), 2);
    }
}
