//! The spread (max minus min) of one field over a joint's window, maintained as the window slides instead of scanned
//! at every judgement, using the monotonic deques of Lemire's streaming maximum-minimum filter (2006). Each value is
//! pushed and dropped once, so a judgement costs O(1) amortised where a scan costs one step per sample. With 80
//! samples, each field of every joint every tick (`Spreads` keeps four), a scan took most of the hold's time on a busy
//! scene.
//!
//! Values are numbered in push order and the window is given by the number of its oldest sample, so it is exactly the
//! joint's samples, whatever their ticks do.
//!
//! The standalone hold computed the spread as a fold over the window that a NaN reset: only the values after the
//! newest NaN count, and a NaN as the newest value makes the spread NaN. That behaviour is kept. Its fold started from
//! (f64::MAX, f64::MIN), which differs from the true extremes only when an infinity is in the window; both results are
//! then +inf or NaN, which no bound of the rule accepts, so every decision is unchanged. An empty window gives NaN
//! where the fold gave -inf, also outside every bound, and the rule never has one: a joint's window always holds its
//! newest sample.

use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Extremes {
    /// Candidates for the maximum: numbers rising and values falling from the front.
    highs: VecDeque<(u64, f64)>,
    /// Candidates for the minimum: numbers rising and values rising from the front.
    lows: VecDeque<(u64, f64)>,
}

impl Extremes {
    /// Adds the window's newest value, numbered `number`. A NaN forgets every value before it.
    pub(super) fn push(&mut self, number: u64, value: f64) {
        if value.is_nan() {
            self.highs.clear();
            self.lows.clear();
            return;
        }
        while self.highs.back().is_some_and(|&(_, high)| high <= value) {
            self.highs.pop_back();
        }
        self.highs.push_back((number, value));
        while self.lows.back().is_some_and(|&(_, low)| low >= value) {
            self.lows.pop_back();
        }
        self.lows.push_back((number, value));
    }

    /// Drops the values numbered before `oldest`, which is now the window's oldest sample.
    pub(super) fn forget_before(&mut self, oldest: u64) {
        while self
            .highs
            .front()
            .is_some_and(|&(number, _)| number < oldest)
        {
            self.highs.pop_front();
        }
        while self
            .lows
            .front()
            .is_some_and(|&(number, _)| number < oldest)
        {
            self.lows.pop_front();
        }
    }

    /// Max minus min of the window's values since its newest NaN; NaN if the newest value is NaN.
    pub(super) fn spread(&self) -> f64 {
        match (self.highs.front(), self.lows.front()) {
            (Some(&(_, high)), Some(&(_, low))) => high - low,
            _ => f64::NAN,
        }
    }
}

#[cfg(test)]
mod tests;
