use super::*;

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn seen(width: &str, height: &str) -> Seen {
    Seen {
        width: units(width),
        height: units(height),
    }
}

#[test]
fn boxes_that_agree_lead_nowhere() {
    assert_eq!(leader(&seen("64", "64"), &units("64"), &units("64")), None);
    assert_eq!(leader(&seen("64", "64"), &units("32"), &units("32")), None);
    assert_eq!(leader(&Seen::default(), &units(""), &units("")), None);
}

#[test]
fn the_box_typed_in_leads() {
    assert_eq!(
        leader(&seen("64", "64"), &units("3"), &units("64")),
        Some(Leader::Width)
    );
    assert_eq!(
        leader(&seen("64", "64"), &units("64"), &units("3")),
        Some(Leader::Height)
    );
    assert_eq!(
        leader(&seen("6", "6"), &units("6"), &units("")),
        Some(Leader::Height),
        "a box emptied leads too"
    );
}

#[test]
fn the_width_leads_when_both_or_neither_were_typed_in() {
    assert_eq!(
        leader(&seen("64", "64"), &units("3"), &units("5")),
        Some(Leader::Width)
    );
    assert_eq!(
        leader(&seen("3", "5"), &units("3"), &units("5")),
        Some(Leader::Width),
        "a row first looked at with two texts"
    );
}

#[test]
fn both_is_one_text_in_each_box() {
    assert_eq!(Seen::both(units("32")), seen("32", "32"));
}

#[test]
fn boxes_as_made_hold_the_default() {
    let limits = Limits {
        most: 64,
        default: 16,
    };
    assert_eq!(Seen::made(limits), seen("16", "16"));
}
