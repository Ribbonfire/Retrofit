use super::*;

fn all_on(_: Part) -> Status {
    Status::On
}

fn parts(view: &View) -> Vec<Part> {
    view.rows.iter().map(|row| row.part).collect()
}

#[test]
fn an_empty_search_shows_every_part_in_order_the_first_picked() {
    let view = view("", None, all_on);
    assert_eq!(parts(&view), Part::ALL);
    assert_eq!(view.found, None);
    assert!(view.rows.iter().all(|row| row.status == Status::On));
    assert_eq!(
        view.rows.iter().map(|row| row.picked).collect::<Vec<_>>(),
        [true, false, false]
    );
    assert_eq!(
        view.card,
        Some(Card {
            part: Part::Optimization,
            status: Status::On,
        })
    );
    assert_eq!(view.note, None);
    assert!(view.all_on);
}

#[test]
fn a_search_matches_names_and_lines_whatever_the_case_and_the_spaces_round_it() {
    assert_eq!(parts(&view("  OUTFIT ", None, all_on)), [Part::Outfit]);
    assert_eq!(parts(&view("editor", None, all_on)), [Part::Maps]);
    assert_eq!(
        parts(&view("s", None, all_on)),
        Part::ALL,
        "every part holds an s"
    );
    let found = view("physics", None, all_on);
    assert_eq!(parts(&found), [Part::Optimization]);
    assert_eq!(found.found, Some(1));
}

#[test]
fn a_search_that_matches_nothing_shows_no_row_and_no_card() {
    let view = view("zeppelin", Some(Part::Maps), all_on);
    assert!(view.rows.is_empty());
    assert_eq!(view.found, Some(0));
    assert_eq!(view.card, None);
}

#[test]
fn the_part_picked_stays_while_it_matches_and_gives_way_to_the_first_match_otherwise() {
    let kept = view("", Some(Part::Maps), all_on);
    assert_eq!(kept.card.map(|card| card.part), Some(Part::Maps));
    assert_eq!(
        kept.rows.iter().filter(|row| row.picked).count(),
        1,
        "one row picked"
    );
    let moved = view("outfit", Some(Part::Maps), all_on);
    assert_eq!(moved.card.map(|card| card.part), Some(Part::Outfit));
    assert!(moved.rows[0].picked);
}

#[test]
fn only_the_first_characters_of_a_long_search_are_matched() {
    let long = format!("{}{}", "x".repeat(MOST_QUERY_CHARS), "outfit");
    assert!(view(&long, None, all_on).rows.is_empty());
    let padded = format!("outfit{}", " ".repeat(MOST_QUERY_CHARS * 2));
    assert_eq!(parts(&view(&padded, None, all_on)), [Part::Outfit]);
}

#[test]
fn a_part_waiting_for_a_restart_is_named_at_the_foot_and_several_are_said_together() {
    let one = |part: Part| match part {
        Part::Optimization => Status::OffAfterRestart,
        _ => Status::On,
    };
    let view_one = view("", None, one);
    assert_eq!(
        view_one.note.as_deref(),
        Some("Optimization turns off after a restart.")
    );
    assert_eq!(
        view_one.rows[0].status,
        Status::OffAfterRestart,
        "the tag says what is set"
    );
    assert!(!view_one.all_on);
    let back_on = |part: Part| match part {
        Part::Maps => Status::OnAfterRestart,
        _ => Status::On,
    };
    assert_eq!(
        view("", None, back_on).note.as_deref(),
        Some("Maps and Editors turns on after a restart.")
    );
    let two = |part: Part| match part {
        Part::Maps => Status::OnAfterRestart,
        Part::Outfit => Status::OffAfterRestart,
        _ => Status::On,
    };
    assert_eq!(
        view("", None, two).note.as_deref(),
        Some("Changes apply after a restart.")
    );
    let off = |part: Part| match part {
        Part::Maps => Status::Off,
        _ => Status::On,
    };
    let maps_off = view("", None, off);
    assert_eq!(maps_off.note, None, "an off part that waits for nothing");
    assert!(!maps_off.all_on);
}

#[test]
fn a_row_click_picks_another_part_and_the_switches_set_only_what_differs() {
    let view = view("", None, all_on);
    assert_eq!(event(Target::Row(2), &view), Some(Event::Pick(Part::Maps)));
    assert_eq!(event(Target::Row(0), &view), None, "picked already");
    assert_eq!(event(Target::Row(3), &view), None, "no such row");
    assert_eq!(
        event(Target::Off, &view),
        Some(Event::Switch(Part::Optimization, false))
    );
    assert_eq!(event(Target::On, &view), None);
    assert_eq!(event(Target::Default, &view), None, "every part on already");
}

#[test]
fn on_turns_a_part_set_off_back_on_and_default_turns_on_parts_the_search_hides() {
    let status = |part: Part| match part {
        Part::Outfit => Status::OffAfterRestart,
        Part::Maps => Status::Off,
        _ => Status::On,
    };
    let outfit = view("outfit", None, status);
    assert_eq!(
        event(Target::On, &outfit),
        Some(Event::Switch(Part::Outfit, true))
    );
    assert_eq!(event(Target::Off, &outfit), None);
    let maps = view("editor", None, status);
    assert_eq!(event(Target::Default, &maps), Some(Event::AllOn));
    let nothing = view("zeppelin", None, status);
    assert_eq!(event(Target::On, &nothing), None, "no card");
    assert_eq!(event(Target::Default, &nothing), Some(Event::AllOn));
}

#[test]
fn the_cards_lines_say_each_status() {
    assert_eq!(tag_text(Status::On), "ON");
    assert_eq!(tag_text(Status::Off), "OFF");
    assert_eq!(tag_text(Status::OffAfterRestart), "OFF AFTER RESTART");
    assert_eq!(tag_text(Status::OnAfterRestart), "ON AFTER RESTART");
    assert_eq!(status_text(Status::On), "On");
    assert_eq!(status_text(Status::Off), "Off");
    assert_eq!(status_text(Status::OffAfterRestart), "Off after restart");
    assert_eq!(status_text(Status::OnAfterRestart), "On after restart");
    assert!(is_set_on(Status::On) && is_set_on(Status::OnAfterRestart));
    assert!(!is_set_on(Status::Off) && !is_set_on(Status::OffAfterRestart));
}
