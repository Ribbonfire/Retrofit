use super::*;

/// Three lines at the 1080p pitch, so the strips come out at their 1080p pixel sizes.
const TEXT_1080P: [i32; 2] = [180, 78];
// At 1080p the strips start below the text's 6 px top margin, its 78 px and an 8 px gap, and are 40 px high.
const STRIPS_TOP: i32 = 92;
const STRIPS_BOTTOM: i32 = 132;
const FINE: [f32; 4] = [1.0, 1.0, 1.0, 0.7];

fn window(longest_ms: f64, ticks_per_second: f64) -> Reading {
    Reading {
        frames_per_second: 60.0,
        ticks_per_second,
        shortest_ms: 1.0,
        mean_ms: 16.7,
        longest_ms,
    }
}

fn recent(readings: &[Reading]) -> VecDeque<Reading> {
    readings.iter().copied().collect()
}

fn at_1080p(readings: &[Reading]) -> Layout {
    layout(TEXT_1080P, 3, &recent(readings)).expect("text with a height")
}

#[test]
fn at_the_1080p_pitch_the_strips_take_the_designed_pixels_under_the_text() {
    let empty = at_1080p(&[]);
    // 40 bars of 3 px, a pixel apart: 159 px. The tick strip sits 24 px right of the frame strip.
    assert_eq!(empty.bars[0].coord, [10, STRIPS_BOTTOM, 3, 0]);
    assert_eq!(empty.bars[39].coord, [10 + 39 * 4, STRIPS_BOTTOM, 3, 0]);
    assert_eq!(empty.dots[0].coord, [193, STRIPS_BOTTOM, 3, 0]);
    assert_eq!(empty.dots[39].coord, [193 + 39 * 4, STRIPS_BOTTOM, 3, 0]);
    // The backing holds the text where the box draws it, the strips below it, and its margins.
    assert_eq!(
        empty.backing,
        [16 - 10, 12 - 6, 10 + 342 + 10, STRIPS_BOTTOM + 8]
    );
    let wide = layout([500, 78], 3, &VecDeque::new()).expect("text with a height");
    assert_eq!(
        wide.backing[2],
        10 + 500 + 10,
        "a wider text widens the backing"
    );
}

#[test]
fn the_lines_mark_60_and_30_frames_a_second_and_the_games_40_ticks() {
    let [sixty, thirty, ticks] = at_1080p(&[]).hairlines;
    // 16.7 ms of 50 is 13.3 px of 40; 33.3 ms 26.7 px; 40 ticks of 48 is 33.3 px.
    assert_eq!(sixty.coord, [10, STRIPS_BOTTOM - 13, 159, 1]);
    assert_eq!(thirty.coord, [10, STRIPS_BOTTOM - 27, 159, 1]);
    assert_eq!(ticks.coord, [193, STRIPS_BOTTOM - 33, 159, 1]);
    for line in [sixty, thirty, ticks] {
        assert_eq!(line.colour, [1.0, 1.0, 1.0, 0.45]);
    }
}

#[test]
fn the_newest_window_is_at_the_right_edge_and_windows_not_counted_yet_have_no_height() {
    let layout = at_1080p(&[window(10.0, 40.0), window(25.0, 40.0)]);
    for slot in 0..38 {
        assert_eq!(layout.bars[slot].coord[3], 0, "slot {slot}");
        assert_eq!(layout.dots[slot].coord[3], 0, "slot {slot}");
    }
    // 10 ms of 50 is 8 px, 25 ms 20 px.
    assert_eq!(
        layout.bars[38].coord,
        [10 + 38 * 4, STRIPS_BOTTOM - 8, 3, 8]
    );
    assert_eq!(
        layout.bars[39].coord,
        [10 + 39 * 4, STRIPS_BOTTOM - 20, 3, 20]
    );
    let many: Vec<_> = (0..45).map(|ms| window(f64::from(ms), 40.0)).collect();
    let layout = at_1080p(&many);
    // The last 40 of 45 are shown: 5 ms on the left, 44 ms on the right.
    assert_eq!(layout.bars[0].coord[3], 4);
    assert_eq!(layout.bars[39].coord[3], 35);
}

#[test]
fn a_bar_is_its_windows_longest_frame_up_to_a_hitch_in_the_colour_of_its_status() {
    let layout = at_1080p(&[
        window(0.01, 40.0),
        window(33.3, 40.0),
        window(40.0, 40.0),
        window(50.0, 40.0),
        window(400.0, 40.0),
    ]);
    let bars = &layout.bars[35..];
    assert_eq!(bars[0].coord[3], 1, "a window of any frames shows");
    assert_eq!(bars[0].colour, FINE);
    assert_eq!(bars[1].colour, FINE, "30 frames a second is not slow yet");
    assert_eq!(bars[2].coord[3], 32);
    assert_eq!(bars[2].colour, Status::Warning.colour());
    assert_eq!(bars[3].coord, [10 + 38 * 4, STRIPS_TOP, 3, 40]);
    assert_eq!(bars[3].colour, Status::Critical.colour());
    assert_eq!(
        bars[4].coord,
        [10 + 39 * 4, STRIPS_TOP, 3, 40],
        "a longer frame tops out"
    );
}

#[test]
fn a_dot_is_its_windows_tick_rate_up_to_48_kept_inside_its_strip() {
    let layout = at_1080p(&[
        window(10.0, 40.0),
        window(10.0, 39.4),
        window(10.0, 29.4),
        window(10.0, 0.0),
        window(10.0, 90.0),
        window(10.0, 39.6),
    ]);
    assert_eq!(layout.dots[39].colour, FINE, "39.6 reads 40");
    let dots = &layout.dots[34..];
    // 40 ticks are 33 px up, with a 3 px dot centred there.
    assert_eq!(dots[0].coord, [193 + 34 * 4, STRIPS_BOTTOM - 33 - 1, 3, 3]);
    assert_eq!(dots[0].colour, FINE);
    assert_eq!(dots[1].colour, Status::Warning.colour(), "39.4 reads 39");
    assert_eq!(dots[2].colour, Status::Critical.colour(), "29.4 reads 29");
    assert_eq!(
        dots[3].coord[1],
        STRIPS_BOTTOM - 3,
        "no ticks rest on the bottom"
    );
    assert_eq!(dots[4].coord[1], STRIPS_TOP, "past 48 rests on the top");
}

#[test]
fn the_strips_scale_with_the_height_of_the_text() {
    let double = layout([360, 156], 3, &recent(&[window(25.0, 40.0)])).expect("text with a height");
    let single = at_1080p(&[window(25.0, 40.0)]);
    // The doubled left margin would pass the text's corner at 16 px, so it shrinks to that: the backing starts at the
    // view's edge and its content sits 4 px further left.
    let doubled =
        |[left, top, width, height]: Coord| [left * 2 - 4, top * 2, width * 2, height * 2];
    assert_eq!(double.backing, [0, 0, 720, 280]);
    assert_eq!(double.bars[39].coord, doubled(single.bars[39].coord));
    assert_eq!(double.dots[0].coord, doubled(single.dots[0].coord));
    // Tiny text still keeps every size at least a pixel.
    let tiny = layout([20, 8], 3, &recent(&[window(25.0, 40.0)])).expect("text with a height");
    assert_eq!(tiny.bars[39].coord[2], 1);
    assert_eq!(tiny.hairlines[0].coord[3], 1);
}

#[test]
fn the_scale_is_the_height_of_one_line_so_fewer_lines_of_the_same_text_draw_larger_strips() {
    let readings = recent(&[window(50.0, 40.0)]);
    let two = layout([180, 78], 2, &readings).expect("text with a height");
    // 78 px in two lines is a 39 px line, 1.5 times the 1080p pitch, so sizes are those of three lines of 117 px.
    let three = layout([180, 117], 3, &readings).expect("text with a height");
    let size = |look: &Look| [look.coord[2], look.coord[3]];
    assert_eq!(size(&two.bars[39]), [5, 60]);
    assert_eq!(size(&two.bars[39]), size(&three.bars[39]));
    assert_eq!(
        two.hairlines.each_ref().map(size),
        three.hairlines.each_ref().map(size)
    );
    // Its strips still start below its own text: a 9 px margin, the 78 px and a 12 px gap.
    assert_eq!(two.bars[39].coord[1], 9 + 78 + 12);
    assert_eq!(
        layout([180, 26], 0, &readings),
        layout([180, 26], 1, &readings),
        "no lines is taken as one"
    );
}

#[test]
fn text_without_a_height_has_no_strips_and_no_size_or_reading_panics() {
    let mut readings = recent(&[
        window(f64::NAN, f64::NAN),
        window(f64::INFINITY, f64::INFINITY),
        window(-5.0, -5.0),
    ]);
    assert_eq!(layout([180, 0], 3, &readings), None);
    assert_eq!(layout([180, -78], 3, &readings), None);
    let huge = layout([i32::MAX, i32::MAX], 3, &readings).expect("text with a height");
    assert_eq!(
        huge,
        layout([8192, 8192], 3, &readings).expect("text with a height")
    );
    let odd = at_1080p(readings.make_contiguous());
    for look in odd.bars.iter().chain(&odd.dots) {
        let [_, top, _, height] = look.coord;
        assert!((STRIPS_TOP..=STRIPS_BOTTOM).contains(&top), "{look:?}");
        assert!(top + height <= STRIPS_BOTTOM, "{look:?}");
    }
}
