//! How closely one answer to a problem agrees with another, used to hold Retrofit's answer against the game's.
//!
//! Two answers agree when max |ours - game| <= 1e-2 max |game|, both over all rows and over the rows with a
//! finite b, and at least 99 % of rows are in the same bound state (inside, at lo, at hi). States are taken
//! against the solve's stage-2 bounds ([`Solver::stage2_bounds`](crate::Solver::stage2_bounds)).

use crate::active_set::UNBOUNDED;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Agreement {
    /// max |ours - game| over max |game|, all rows.
    pub rel: f64,
    /// The same over the rows whose b is finite.
    pub rel_finite: f64,
    /// The share of rows in the same bound state.
    pub same_state: f64,
}

impl Agreement {
    /// `ours` against `game`, row by row; `b` decides which rows are finite, `lo` and `hi` are stage 2's. A value that
    /// is not finite, in either answer, puts the differences at infinity.
    ///
    /// # Panics
    /// If the five slices differ in length.
    pub fn measure(b: &[f32], ours: &[f32], game: &[f32], lo: &[f64], hi: &[f64]) -> Self {
        let n = b.len();
        assert!(
            ours.len() == n && game.len() == n && lo.len() == n && hi.len() == n,
            "an agreement needs five slices of one length"
        );
        let (mut diff, mut diff_finite, mut scale, mut scale_finite, mut same) =
            (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0usize);
        for i in 0..n {
            let (o, g) = (f64::from(ours[i]), f64::from(game[i]));
            // `max` would drop a NaN.
            let d = if o.is_finite() && g.is_finite() {
                (o - g).abs()
            } else {
                f64::INFINITY
            };
            diff = diff.max(d);
            scale = scale.max(g.abs());
            if b[i].is_finite() {
                diff_finite = diff_finite.max(d);
                scale_finite = scale_finite.max(g.abs());
            }
            same += usize::from(state(o, lo[i], hi[i]) == state(g, lo[i], hi[i]));
        }
        Self {
            rel: relative(diff, scale),
            rel_finite: relative(diff_finite, scale_finite),
            same_state: same as f64 / n.max(1) as f64,
        }
    }

    /// Whether the two answers agree by the criterion.
    pub fn matches(&self) -> bool {
        self.rel <= 1e-2 && self.rel_finite <= 1e-2 && self.same_state >= 0.99
    }
}

// An infinite answer makes both infinite, and their quotient a NaN.
fn relative(difference: f64, scale: f64) -> f64 {
    if difference.is_infinite() {
        difference
    } else {
        difference / scale.max(1e-30)
    }
}

// 0 inside, 1 at lo, 2 at hi, 3 at both (a pinned row); a bound at f32::MAX or beyond counts as none.
fn state(x: f64, lo: f64, hi: f64) -> u8 {
    let at_lo = lo > -UNBOUNDED && x <= lo + 1e-5 * (1.0 + lo.abs());
    let at_hi = hi < UNBOUNDED && x >= hi - 1e-5 * (1.0 + hi.abs());
    u8::from(at_lo) | (u8::from(at_hi) << 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_at_a_bound_within_its_margin_and_never_at_an_unbounded_one() {
        assert_eq!(state(0.0, 0.0, 1.0), 1);
        assert_eq!(state(1.0 - 1e-6, 0.0, 1.0), 2);
        assert_eq!(state(0.5, 0.0, 1.0), 0);
        assert_eq!(state(2.0, 2.0, 2.0), 3);
        assert_eq!(state(-1e30, -UNBOUNDED, UNBOUNDED), 0);
    }

    #[test]
    fn rows_with_an_infinite_b_count_only_in_the_overall_difference() {
        let (lo, hi) = ([-UNBOUNDED; 2], [UNBOUNDED; 2]);
        let agreement =
            Agreement::measure(&[1.0, f32::INFINITY], &[1.0, 5.0], &[1.0, 4.0], &lo, &hi);
        assert_eq!(agreement.rel, 0.25);
        assert_eq!(agreement.rel_finite, 0.0);
        assert_eq!(agreement.same_state, 1.0);
        assert!(!agreement.matches());
    }

    #[test]
    fn a_value_that_is_not_finite_is_no_agreement() {
        let (b, lo, hi) = ([1.0; 2], [-UNBOUNDED; 2], [UNBOUNDED; 2]);
        for bad in [f32::NAN, f32::INFINITY] {
            for (ours, game) in [
                ([1.0, bad], [1.0; 2]),
                ([1.0; 2], [1.0, bad]),
                ([bad; 2], [bad; 2]),
            ] {
                let agreement = Agreement::measure(&b, &ours, &game, &lo, &hi);
                assert_eq!(
                    (agreement.rel, agreement.rel_finite),
                    (f64::INFINITY, f64::INFINITY)
                );
                assert!(!agreement.matches());
            }
        }
    }

    #[test]
    fn one_row_in_a_hundred_may_differ_in_state() {
        let n = 100;
        let (b, lo, hi) = (vec![1.0; n], vec![0.0; n], vec![UNBOUNDED; n]);
        let game = vec![1.0; n];
        let mut ours = game.clone();
        ours[0] = 0.0;
        let one = Agreement::measure(&b, &ours, &game, &lo, &hi);
        assert_eq!(one.same_state, 0.99);
        ours[1] = 0.0;
        assert!(Agreement::measure(&b, &ours, &game, &lo, &hi).same_state < 0.99);
    }

    #[test]
    #[should_panic(expected = "five slices of one length")]
    fn slices_of_different_lengths_are_refused() {
        let _ = Agreement::measure(&[1.0], &[1.0, 2.0], &[1.0], &[0.0], &[1.0]);
    }
}
