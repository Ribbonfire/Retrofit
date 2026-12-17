use super::*;

fn at_1080() -> ListPlaces {
    ListPlaces::at(1080)
}

#[test]
fn at_1080p_the_sections_stand_as_designed() {
    let list = at_1080();
    assert_eq!(list.list, LIST);
    let sections = list.sections(Some(4), Some(Filling::Rows(7)));
    assert_eq!(sections.retrofit, Some(10), "RETROFIT at 206 in the view");
    assert_eq!(sections.workshop, Some(434), "WORKSHOP at 630 in the view");
    assert_eq!(list.row(10, 0), [0, 62, 536, 80], "the first part at 258");
    assert_eq!(list.row(434, 0), [0, 486, 536, 80], "the first item at 682");
    assert_eq!(sections.content, 486 + 6 * 90 + 80 + BOTTOM);
}

#[test]
fn a_hidden_section_takes_no_room_and_an_empty_one_only_its_head() {
    let list = at_1080();
    let workshop_only = list.sections(None, Some(Filling::Rows(2)));
    assert_eq!(workshop_only.retrofit, None);
    assert_eq!(workshop_only.workshop, Some(TOP));
    let no_parts = list.sections(Some(0), None);
    assert_eq!(no_parts.content, TOP + 42 + BOTTOM);
    let message = list.sections(None, Some(Filling::Message { retry: false }));
    assert_eq!(message.content, TOP + 116 + BOTTOM);
    let retry = list.sections(None, Some(Filling::Message { retry: true }));
    assert_eq!(retry.content, TOP + 164 + BOTTOM);
}

#[test]
fn the_rows_in_sight_are_those_whose_any_part_is_in_the_window() {
    let list = at_1080();
    let section = 434;
    assert_eq!(
        list.rows_in_sight(section, 7, 0),
        (0, 4),
        "682 to 980 in the view"
    );
    assert_eq!(list.rows_in_sight(section, 0, 0), (0, 0));
    // Scrolled exactly to the first row's bottom edge: that row is out of view and the next is in.
    let first_foot = section + 52 + 80;
    assert_eq!(list.rows_in_sight(section, 7, first_foot).0, 1);
    assert_eq!(list.rows_in_sight(section, 7, first_foot - 1).0, 0);
    assert_eq!(
        list.rows_in_sight(section, 3, 5000),
        (3, 0),
        "past the last row"
    );
    let (first, count) = list.rows_in_sight(section, 500, 3000);
    assert!((9..=WORKSHOP_SLOTS).contains(&count), "{count}");
    let [_, top, _, height] = list.row(section, first);
    assert!(top + height > 3000 && top <= 3000 + 90, "{top}");
}

#[test]
fn no_scroll_offset_ever_shows_more_rows_than_there_are_slots() {
    for height in [720, 768, 1080, 1440, 2160] {
        let list = ListPlaces::at(height);
        for offset in 0..3000 {
            let (first, count) = list.rows_in_sight(0, 1000, offset);
            let after = list.row(0, first + count);
            assert!(
                after[1] - offset >= list.window(),
                "{height}: a row in sight with no slot at {offset}"
            );
        }
    }
}

#[test]
fn the_thumb_shows_the_windows_share_and_where_it_is_and_none_while_all_fits() {
    let list = at_1080();
    let window = list.window();
    assert_eq!(list.thumb(window, 0), None);
    let [left, top, width, track] = TRACK;
    assert_eq!(
        list.thumb(window * 2, 0),
        Some([left, top, width, track / 2])
    );
    assert_eq!(
        list.thumb(window * 2, window),
        Some([left, top + track - track / 2, width, track / 2])
    );
    assert_eq!(
        list.thumb(window * 100, 0).map(|thumb| thumb[3]),
        Some(LEAST_THUMB)
    );
    let past = list.thumb(window * 2, 10 * window);
    assert_eq!(
        past,
        list.thumb(window * 2, window),
        "a scroll past the end is the end"
    );
}

#[test]
fn the_wheel_moves_a_row_a_notch_within_the_content() {
    let list = at_1080();
    let content = list.window() + 1000;
    assert_eq!(list.scrolled(0, -120, content), 90, "down");
    assert_eq!(list.scrolled(200, 120, content), 110, "up");
    assert_eq!(list.scrolled(50, 240, content), 0);
    assert_eq!(list.scrolled(950, -240, content), 1000);
    assert_eq!(
        list.scrolled(0, -120, list.window()),
        0,
        "nothing to scroll"
    );
    assert_eq!(list.scrolled(0, i32::MIN, content), 1000);
    assert_eq!(list.clamped(-5, content), 0);
}

#[test]
fn a_dragged_thumb_takes_the_list_with_it_from_end_to_end() {
    let list = at_1080();
    let content = list.window() * 2;
    let [_, top, _, track] = TRACK;
    let travel = track - track / 2;
    assert_eq!(list.dragged(0, travel, content), list.window());
    assert_eq!(list.dragged(0, travel / 2, content), list.window() / 2);
    assert_eq!(list.dragged(list.window(), -travel, content), 0);
    assert_eq!(list.dragged(0, i32::MIN, content), 0);
    assert_eq!(list.dragged(0, i32::MAX, content), list.window());
    assert_eq!(list.dragged(0, 100, list.window()), 0, "nothing to scroll");
    assert_eq!(list.grabbed(100, top + 60, content), 100, "on the thumb");
    let middle = top + track / 4;
    assert_eq!(
        list.grabbed(0, middle + travel / 2, content),
        list.window() / 2,
        "below it: the thumb's middle comes to the mouse"
    );
    assert_eq!(list.grabbed(list.window(), top, content), 0, "above it");
}

#[test]
fn reveal_scrolls_just_enough_to_show_a_place_whole() {
    let list = at_1080();
    let content = 5000;
    let window = list.window();
    assert_eq!(list.reveal(0, [0, 100, 536, 80], content), 0);
    assert_eq!(list.reveal(0, [0, window, 536, 80], content), 80);
    assert_eq!(list.reveal(1000, [0, 900, 536, 80], content), 900);
    assert_eq!(
        list.reveal(0, [0, 4990, 536, 80], content),
        content - window
    );
}

#[test]
fn every_part_of_the_list_scales_with_the_view() {
    let list = ListPlaces::at(768);
    assert_eq!(list.list, [26, 139, 400, 558]);
    assert_eq!(list.row_step, 64);
    assert_eq!(list.row, [381, 57]);
}
