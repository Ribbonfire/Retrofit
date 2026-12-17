use super::*;

// The game's top graphics level: 280, 590, 1250 and 2944 m, squared, as its radii table holds them.
const TOP: [f32; SIZES] = [78_400.0, 348_100.0, 1_562_500.0, 8_667_136.0];

fn radii_in_metres(reach: &Reach) -> Vec<f32> {
    reach
        .radii
        .iter()
        .map(|squared| squared.sqrt().round())
        .collect()
}

#[test]
fn the_default_reaches_four_kilometres_with_the_top_levels_proportions() {
    let reach = Reach::at(DEFAULT_METRES, TOP);
    assert_eq!(
        reach.regions, 13,
        "six 736 m regions out each way and the centre's"
    );
    assert_eq!(
        radii_in_metres(&reach),
        [380.0, 802.0, 1698.0, 4000.0].repeat(LEVELS),
        "the same row at every level"
    );
    assert_eq!(
        reach.cells, [126; LEVELS],
        "4000 m out each way in 64 m cells, and the centre's"
    );
}

#[test]
fn the_top_levels_own_huge_radius_gives_back_its_own_row() {
    let reach = Reach::at(2944, TOP);
    assert_eq!(reach.radii[..SIZES], TOP);
    assert_eq!(
        reach.cells, [93; LEVELS],
        "the game's own cells walked at its top level"
    );
}

#[test]
fn the_ground_reaches_the_far_side_of_the_largest_world_and_the_objects_stop_at_their_most() {
    let reach = Reach::at(*METRES.end(), TOP);
    assert_eq!(reach.regions, 47, "the 47 regions of the full-ground trial");
    assert_eq!(reach.radii, Reach::at(OBJECTS_MOST_METRES, TOP).radii);
    assert_eq!(reach.cells, Reach::at(OBJECTS_MOST_METRES, TOP).cells);
    let middle = Reach::at(8000, TOP);
    assert_eq!(middle.regions, 2 * 11 + 1);
    assert_eq!(middle.radii, reach.radii);
}

#[test]
fn a_distance_outside_the_range_is_taken_at_its_edge() {
    assert_eq!(Reach::at(0, TOP), Reach::at(*METRES.start(), TOP));
    assert_eq!(Reach::at(u32::MAX, TOP), Reach::at(*METRES.end(), TOP));
    let least = Reach::at(*METRES.start(), TOP);
    assert_eq!(least.regions, 5);
    assert_eq!(least.radii[SIZES - 1].sqrt().round(), 1000.0);
    assert_eq!(least.cells, [33; LEVELS]);
}

#[test]
fn a_region_more_starts_one_metre_past_a_whole_number_of_regions() {
    assert_eq!(Reach::at(1472, TOP).regions, 5);
    assert_eq!(Reach::at(1473, TOP).regions, 7);
}

#[test]
fn the_setting_is_kept_inside_the_range() {
    set_distance(5);
    assert_eq!(distance(), *METRES.start());
    set_distance(20_000);
    assert_eq!(distance(), *METRES.end());
    set_distance(DEFAULT_METRES);
    assert_eq!(distance(), DEFAULT_METRES);
}

#[test]
fn the_editor_is_gone_a_second_after_its_last_set_centre() {
    let now = Instant::now();
    assert!(!is_stale(None, now), "nothing followed, nothing to forget");
    assert!(!is_stale(Some(now), now));
    assert!(
        !is_stale(Some(now), now + STALE),
        "a second exactly is still the editor's"
    );
    assert!(is_stale(Some(now), now + STALE + Duration::from_millis(1)));
    assert!(
        !is_stale(Some(now + STALE), now),
        "a stamp later than the clock is fresh"
    );
}
