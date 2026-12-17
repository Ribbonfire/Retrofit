use std::collections::VecDeque;

use super::*;
use crate::hooks::optimization::test_choices::Choices;

// The reference spread, as rule v4 computed it before `Extremes` and as the standalone hold (`vsr_hold`) still does: a
// fold over the window that a NaN resets.
fn plain_spread(window: &VecDeque<f64>) -> f64 {
    let (lo, hi) = window.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &v| {
        if v.is_nan() {
            (f64::NAN, f64::NAN)
        } else {
            (lo.min(v), hi.max(v))
        }
    });
    hi - lo
}

// Slides a window over `steps` values and checks `same` on the two spreads after every step. Each step pushes one
// value; once the window has reached its size it slides at that size, and now and then gets a new size from 1 to 100
// (the rule's is 80), growing to it one value per step or shrinking to it at once, as the rule does after a gap in
// ticks, without ever dropping the newest value. The values come in runs of up to 40: drawn from `values`, or a ramp
// rising or falling from the last number, which keeps one deque as long as the window.
fn slide(values: &[f64], steps: usize, seed: u64, same: impl Fn(f64, f64, &VecDeque<f64>)) {
    let mut choices = Choices::new(seed);
    let mut window: VecDeque<f64> = VecDeque::new();
    let mut extremes = Extremes::default();
    let mut number = 0u64;
    let (mut size, mut stretch, mut ramp, mut last) = (1, 0, None, 0.0);
    let (mut longest, mut largest_drop) = (0, 0);
    for _ in 0..steps {
        if stretch == 0 {
            stretch = 1 + choices.below(40);
            ramp = choices.pick(&[None, Some(-0.004), Some(0.004)]);
        }
        stretch -= 1;
        let value = match ramp {
            Some(step) => last + step,
            None => choices.pick(values),
        };
        if !value.is_nan() {
            last = value;
        }
        window.push_back(value);
        extremes.push(number, value);
        number += 1;
        if window.len() >= size && choices.below(16) == 0 {
            size = 1 + choices.below(100);
        }
        let before = window.len();
        while window.len() > size {
            window.pop_front();
        }
        longest = longest.max(before);
        largest_drop = largest_drop.max(before - window.len());
        extremes.forget_before(number - window.len() as u64);
        same(extremes.spread(), plain_spread(&window), &window);
    }
    assert!(
        longest > 80 && largest_drop >= 40,
        "seed {seed}: the window reached only {longest} and dropped at most {largest_drop} at once"
    );
}

#[test]
fn the_spread_equals_a_plain_fold_on_finite_values_and_nans() {
    // Few distinct values, so ties, repeats and signed zeros come often.
    let values = [0.0, -0.0, 0.005, 0.01, -0.01, 3.25, -7.5, 0.005, f64::NAN];
    for seed in 1..=64 {
        slide(&values, 2_000, seed, |ours, plain, window| {
            assert!(
                ours == plain || (ours.is_nan() && plain.is_nan()),
                "seed {seed}: ours {ours}, the plain fold {plain}, window {window:?}"
            );
        });
    }
}

#[test]
fn with_an_infinity_in_the_window_both_spreads_are_outside_every_bound() {
    let values = [0.0, 0.005, -1.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN];
    for seed in 1..=64 {
        slide(&values, 2_000, seed, |ours, plain, window| {
            if ours.is_finite() || plain.is_finite() {
                assert!(
                    ours == plain,
                    "seed {seed}: ours {ours}, the plain fold {plain}, window {window:?}"
                );
            } else {
                assert!(
                    !ours.is_finite() && !plain.is_finite(),
                    "seed {seed}: ours {ours}, the plain fold {plain}, window {window:?}"
                );
            }
        });
    }
}

#[test]
fn a_newest_nan_makes_the_spread_nan_and_hides_every_value_before_it() {
    let mut extremes = Extremes::default();
    for (number, value) in [0.5, f64::NAN].into_iter().enumerate() {
        extremes.push(number as u64, value);
    }
    assert!(extremes.spread().is_nan(), "the newest value is a NaN");
    extremes.push(2, 0.0);
    extremes.push(3, 0.001);
    assert_eq!(
        extremes.spread(),
        0.001,
        "only the values after the NaN count"
    );
    extremes.forget_before(3);
    assert_eq!(extremes.spread(), 0.0, "one value left");
}

#[test]
fn dropping_the_oldest_values_drops_their_extremes() {
    let mut extremes = Extremes::default();
    for (number, value) in [9.0, -9.0, 1.0, 2.0].into_iter().enumerate() {
        extremes.push(number as u64, value);
    }
    assert_eq!(extremes.spread(), 18.0);
    extremes.forget_before(1);
    assert_eq!(extremes.spread(), 11.0, "the 9.0 is gone, the -9.0 stays");
    extremes.forget_before(2);
    assert_eq!(extremes.spread(), 1.0);
}
