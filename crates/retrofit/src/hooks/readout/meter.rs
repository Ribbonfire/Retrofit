//! Frames and the game's ticks counted over windows of wall-clock time, read out once per window.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// The length of one reading's window: two readings a second, steady enough to read and quick to follow a change.
pub const WINDOW: Duration = Duration::from_millis(500);
/// How many recent windows the tick rate is measured over, about two seconds. A window ends on a frame, so it runs a
/// little past its length and holds 20 or 21 of the game's 40 ticks a second: over a single window a steady rate
/// alternates between 39 and 41, while over two seconds the rounded rate is off by less than half a tick a second.
const TICK_WINDOWS: usize = 4;
/// A gap between two frames this long (a loading screen, a dragged window) restarts the count.
const GAP: Duration = Duration::from_secs(1);
/// A higher rate cannot be the game's ticks: its counters were reset, as happens when a world loads.
const MOST_TICKS_PER_SECOND: f64 = 1000.0;
/// How many recent windows Detailed looks back over, 20 s: the span of the 1 % low, and one strip bar per window.
pub const SPAN_WINDOWS: usize = 40;
/// The 1 % low's share: the frame time that this share of frames exceeds.
const LOW_SHARE: f64 = 0.01;

/// One window's frames per second and frame times in milliseconds, plus the ticks per second over recent windows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub frames_per_second: f64,
    pub ticks_per_second: f64,
    pub shortest_ms: f64,
    pub mean_ms: f64,
    pub longest_ms: f64,
}

#[derive(Debug, Default)]
pub struct Meter {
    window: Option<Window>,
    /// Start and end of each recent window, oldest first; the span of the tick rate.
    edges: VecDeque<Edge>,
    /// Frame times of the recent windows and of the current one, in microseconds, oldest first, and how many frames
    /// each recent window held; the span of the 1 % low.
    frame_times: VecDeque<u32>,
    window_frames: VecDeque<u32>,
    /// Scratch buffer the 1 % low sorts a copy of the frame times in, kept so readings stop allocating once it has
    /// grown.
    sorted: Vec<u32>,
    /// Readings of the recent windows, oldest first; the strips' span.
    recent: VecDeque<Reading>,
}

#[derive(Debug)]
struct Window {
    start: Instant,
    last: Instant,
    /// Frames since the start, each timed from the frame before it.
    frames: u32,
    shortest: Duration,
    longest: Duration,
}

#[derive(Clone, Copy, Debug)]
struct Edge {
    at: Instant,
    tick: u32,
}

impl Window {
    fn starting(now: Instant) -> Self {
        Self {
            start: now,
            last: now,
            frames: 0,
            shortest: Duration::MAX,
            longest: Duration::ZERO,
        }
    }
}

impl Meter {
    /// Discards what has been counted: the next frame starts a new window and tick span (`start_over`).
    pub fn reset(&mut self) {
        self.window = None;
    }

    /// Counts a frame shown at `now` while the game's tick counter is `tick`. Returns a reading once the window has run
    /// its length.
    pub fn frame(&mut self, now: Instant, tick: u32) -> Option<Reading> {
        let edge = Edge { at: now, tick };
        let Some(window) = &mut self.window else {
            self.start_over(edge);
            return None;
        };
        let frame = now.saturating_duration_since(window.last);
        if frame >= GAP {
            self.start_over(edge);
            return None;
        }
        window.frames += 1;
        window.shortest = window.shortest.min(frame);
        window.longest = window.longest.max(frame);
        window.last = now;
        // Below GAP, so far under u32::MAX microseconds.
        self.frame_times.push_back(frame.as_micros() as u32);
        let elapsed = now.saturating_duration_since(window.start);
        if elapsed < WINDOW {
            return None;
        }
        let seconds = elapsed.as_secs_f64();
        let frames_per_second = f64::from(window.frames) / seconds;
        let mean_ms = seconds * 1000.0 / f64::from(window.frames);
        let (shortest_ms, longest_ms) = (millis(window.shortest), millis(window.longest));
        self.window_frames.push_back(window.frames);
        *window = Window::starting(now);
        if self.window_frames.len() > SPAN_WINDOWS
            && let Some(oldest) = self.window_frames.pop_front()
        {
            self.frame_times.drain(..oldest as usize);
        }
        if self.edges.len() > TICK_WINDOWS {
            self.edges.pop_front();
        }
        self.edges.push_back(edge);
        let first = self.edges[0];
        let ticks_per_second = f64::from(tick.wrapping_sub(first.tick))
            / now.saturating_duration_since(first.at).as_secs_f64();
        if ticks_per_second > MOST_TICKS_PER_SECOND {
            // The ticks before the reset belong to no rate, so the tick span restarts at this edge.
            self.edges.clear();
            self.edges.push_back(edge);
            return None;
        }
        let reading = Reading {
            frames_per_second,
            ticks_per_second,
            shortest_ms,
            mean_ms,
            longest_ms,
        };
        if self.recent.len() == SPAN_WINDOWS {
            self.recent.pop_front();
        }
        self.recent.push_back(reading);
        Some(reading)
    }

    /// The readings of the last 20 s, oldest first; empty right after the count restarts.
    pub fn recent(&self) -> &VecDeque<Reading> {
        &self.recent
    }

    /// The frame rate at the frame time that 1 % of the last 20 s's frames exceeded (nearest rank). A stutter pulls it
    /// down while the mean hardly moves. `None` before any frame is counted.
    pub fn low_fps(&mut self) -> Option<f64> {
        let count = self.frame_times.len();
        if count == 0 {
            return None;
        }
        self.sorted.clear();
        self.sorted.extend(&self.frame_times);
        // Nearest rank of the 99th percentile, 1-based ceil(0.99 n), as an index.
        let rank = ((count as f64) * (1.0 - LOW_SHARE)).ceil() as usize - 1;
        let (_, &mut micros, _) = self.sorted.select_nth_unstable(rank.min(count - 1));
        Some(1_000_000.0 / f64::from(micros.max(1)))
    }

    fn start_over(&mut self, edge: Edge) {
        self.window = Some(Window::starting(edge.at));
        self.edges.clear();
        self.edges.push_back(edge);
        self.frame_times.clear();
        self.window_frames.clear();
        self.recent.clear();
    }
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests;
