use super::*;

// Counts `frames`, each given as its milliseconds after `start` and its tick. Returns the last frame's reading; every
// earlier frame must give none.
fn reading(meter: &mut Meter, start: Instant, frames: &[(u64, u32)]) -> Option<Reading> {
    let ((last_millis, last_tick), before) = frames.split_last().expect("a frame");
    for &(millis, tick) in before {
        let read = meter.frame(start + Duration::from_millis(millis), tick);
        assert_eq!(read, None, "at {millis} ms");
    }
    meter.frame(start + Duration::from_millis(*last_millis), *last_tick)
}

#[test]
fn a_reading_counts_the_frames_and_ticks_of_its_window_and_its_frame_times() {
    let start = Instant::now();
    let mut meter = Meter::default();
    // Frames 10, 30 and 460 ms long: 3 frames in 0.5 s, 20 ticks.
    let read = reading(
        &mut meter,
        start,
        &[(0, 100), (10, 100), (40, 102), (500, 120)],
    )
    .expect("a window ran its length");
    assert_eq!(read.frames_per_second, 6.0);
    assert_eq!(read.ticks_per_second, 40.0);
    assert!((read.shortest_ms - 10.0).abs() < 1e-9, "{read:?}");
    assert!((read.longest_ms - 460.0).abs() < 1e-9, "{read:?}");
    assert!((read.mean_ms - 500.0 / 3.0).abs() < 1e-9, "{read:?}");
    // The next window starts where this one ended.
    assert_eq!(meter.frame(start + Duration::from_millis(999), 140), None);
    let next = meter.frame(start + Duration::from_millis(1000), 140);
    assert_eq!(next.map(|read| read.ticks_per_second), Some(40.0));
}

#[test]
fn no_reading_before_the_window_ends() {
    let start = Instant::now();
    let mut meter = Meter::default();
    let short = WINDOW.as_millis() as u64 - 1;
    assert_eq!(reading(&mut meter, start, &[(0, 0), (short, 20)]), None);
}

#[test]
fn a_long_gap_or_reset_counters_start_the_count_over() {
    let start = Instant::now();
    let mut meter = Meter::default();
    let rate = |read: Option<Reading>| read.map(|read| read.ticks_per_second);
    // A second without frames while the game kept ticking: the frame at 1100 ms starts a new window and tick span
    // instead of closing the ones from 0 ms.
    assert_eq!(
        reading(
            &mut meter,
            start,
            &[(0, 0), (100, 4), (1100, 100), (1590, 120)]
        ),
        None
    );
    let after_gap = meter.frame(start + Duration::from_millis(1600), 120);
    assert_eq!(rate(after_gap), Some(40.0));
    // The counters are reset by a world load: the tick goes back, which wraps to an implausible rate.
    let mut meter = Meter::default();
    assert_eq!(reading(&mut meter, start, &[(0, 5000), (500, 3)]), None);
    // The window after it gives a reading again, its ticks counted from the reset.
    let after_reset = meter.frame(start + Duration::from_millis(1000), 23);
    assert_eq!(rate(after_reset), Some(40.0));
    meter.reset();
    let restarted = reading(&mut meter, start, &[(1600, 50), (2100, 70)]);
    assert_eq!(rate(restarted), Some(40.0));
}

#[test]
fn a_steady_tick_rate_reads_steady_once_the_count_spans_two_seconds() {
    // 75 frames a second against the game's 40 ticks, a tick 7 ms into the first frame. A window then runs 38 frames,
    // 506.7 ms, and its 20 or 21 ticks over its own length alone read 39 and 41 alternately, never 40.
    let start = Instant::now();
    let mut meter = Meter::default();
    let mut readings = Vec::new();
    for frame in 0..750 {
        let at = Duration::from_secs_f64(f64::from(frame) / 75.0);
        let tick = ((at.as_secs_f64() + 0.007) / 0.025) as u32;
        if let Some(read) = meter.frame(start + at, tick) {
            readings.push((at, read.ticks_per_second));
        }
    }
    assert_eq!(readings.len(), 19, "{readings:?}");
    for (at, rate) in readings {
        if at >= Duration::from_secs(2) {
            assert_eq!(rate.round(), 40.0, "{rate} at {at:?}");
        } else {
            assert!((rate - 40.0).abs() < 2.0, "{rate} at {at:?}");
        }
    }
}

#[test]
fn the_wrapping_tick_still_reads_its_rate() {
    let start = Instant::now();
    let mut meter = Meter::default();
    let read = reading(&mut meter, start, &[(0, u32::MAX - 9), (500, 10)]);
    assert_eq!(read.map(|read| read.ticks_per_second), Some(40.0));
}

#[test]
fn the_1_percent_low_is_the_rate_of_the_frame_that_1_percent_of_the_frames_are_longer_than() {
    let start = Instant::now();
    let mut at = Duration::ZERO;
    let mut frame = |meter: &mut Meter, length: u64| {
        at += Duration::from_millis(length);
        meter.frame(start + at, 0);
    };
    // 200 frames of 10 ms but `long` of 40 ms, after the frame that starts the count.
    let mut low_with = |long: usize| {
        let mut meter = Meter::default();
        assert_eq!(meter.low_fps(), None, "no frame counted");
        frame(&mut meter, 0);
        for i in 0..200 {
            frame(&mut meter, if i < long { 40 } else { 10 });
        }
        meter.low_fps().expect("frames counted")
    };
    // Two of 200 is 1 %: no more than 1 % of the frames are longer than 10 ms.
    assert_eq!(low_with(2), 100.0);
    assert_eq!(low_with(3), 25.0, "1.5 % of the frames are 40 ms long");
    assert_eq!(low_with(0), 100.0);
}

#[test]
fn the_1_percent_low_forgets_windows_older_than_20_seconds_and_starts_over_after_a_gap() {
    let start = Instant::now();
    let mut meter = Meter::default();
    let mut at = Duration::ZERO;
    let mut frame = |meter: &mut Meter, length: u64| {
        at += Duration::from_millis(length);
        meter.frame(start + at, 0);
    };
    frame(&mut meter, 0);
    // Two windows of 40 ms frames (13 of them fill a 500 ms window), then 38 windows of fifty 10 ms frames: the 40
    // windows of the last 20 s, with 26 slow frames out of 1926, more than 1 %.
    for _ in 0..2 * 13 {
        frame(&mut meter, 40);
    }
    for _ in 0..38 * 50 {
        frame(&mut meter, 10);
    }
    assert_eq!(meter.recent().len(), SPAN_WINDOWS);
    assert_eq!(
        meter.low_fps(),
        Some(25.0),
        "both slow windows are in the 20 s"
    );
    // One more window: the oldest drops out with its 13 slow frames, and the other 13 are under 1 % of the 1963 left.
    for _ in 0..50 {
        frame(&mut meter, 10);
    }
    assert_eq!(
        meter.low_fps(),
        Some(100.0),
        "the oldest slow window left the 20 s"
    );
    // A gap restarts the count, frame times included.
    frame(&mut meter, 400);
    frame(&mut meter, 1500);
    assert_eq!(meter.low_fps(), None);
}

#[test]
fn the_strips_keep_the_last_40_readings_and_start_over_with_the_count() {
    let start = Instant::now();
    let mut meter = Meter::default();
    let mut at = Duration::ZERO;
    meter.frame(start, 0);
    // One frame per window, each a millisecond longer than the last, so no two readings are equal.
    let mut readings = Vec::new();
    for window in 1..=45 {
        at += Duration::from_millis(500 + window);
        readings.extend(meter.frame(start + at, window as u32 * 20));
    }
    assert_eq!(readings.len(), 45);
    assert_eq!(meter.recent().len(), SPAN_WINDOWS);
    assert_eq!(
        meter.recent().iter().copied().collect::<Vec<_>>(),
        readings[5..]
    );
    at += Duration::from_millis(1500);
    meter.frame(start + at, 1000);
    assert!(meter.recent().is_empty(), "a gap starts the count over");
    at += Duration::from_millis(500);
    assert!(meter.frame(start + at, 1020).is_some());
    meter.reset();
    meter.frame(start + at, 1020);
    assert!(meter.recent().is_empty(), "so does a reset");
}
