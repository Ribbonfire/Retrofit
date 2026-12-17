use super::*;

/// The New World window's limits, and the New Tile window's.
const WORLD: Limits = Limits {
    most: 256,
    default: 64,
};
const TILE: Limits = Limits {
    most: 64,
    default: 16,
};

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn side(cells: i32, read: Read) -> Side {
    Side { cells, read }
}

#[test]
fn digits_inside_the_range_are_the_side() {
    assert_eq!(WORLD.parse(&utf16("60")), side(60, Read::Number));
    assert_eq!(WORLD.parse(&utf16("1")), side(1, Read::Number));
    assert_eq!(WORLD.parse(&utf16("256")), side(256, Read::Number));
    assert_eq!(TILE.parse(&utf16("64")), side(64, Read::Number));
    assert_eq!(
        WORLD.parse(&utf16(" 200 ")),
        side(200, Read::Number),
        "spaces round"
    );
    assert_eq!(WORLD.parse(&utf16("007")), side(7, Read::Number));
}

#[test]
fn a_number_past_the_range_is_taken_at_its_nearer_end() {
    assert_eq!(
        WORLD.parse(&utf16("0")),
        side(1, Read::Clamped(Past::Least))
    );
    assert_eq!(
        WORLD.parse(&utf16("257")),
        side(256, Read::Clamped(Past::Most))
    );
    assert_eq!(
        TILE.parse(&utf16("65")),
        side(64, Read::Clamped(Past::Most))
    );
    assert_eq!(TILE.parse(&utf16("0")), side(1, Read::Clamped(Past::Least)));
    assert_eq!(
        WORLD.parse(&utf16("99999999999999999999999")),
        side(256, Read::Clamped(Past::Most))
    );
    // A negative side counts as under 1, not as no number.
    assert_eq!(
        TILE.parse(&utf16("-5")),
        side(1, Read::Clamped(Past::Least))
    );
    assert_eq!(
        WORLD.parse(&utf16(" -0 ")),
        side(1, Read::Clamped(Past::Least))
    );
    assert_eq!(
        WORLD.parse(&utf16("-99999999999999999999999")),
        side(1, Read::Clamped(Past::Least))
    );
}

#[test]
fn anything_but_digits_is_the_windows_default() {
    for text in [
        "", "   ", "-", "--5", "- 5", "6 0", "60x", "x", "1e3", "٦٠", "+60", "60.5",
    ] {
        assert_eq!(WORLD.parse(&utf16(text)), WORLD.default_side(), "{text:?}");
        assert_eq!(
            TILE.parse(&utf16(text)),
            side(16, Read::NotANumber),
            "{text:?}"
        );
    }
    assert_eq!(WORLD.default_side(), side(64, Read::NotANumber));
}

#[test]
fn at_most_caps_each_side_apart() {
    let sides = Sides {
        width: side(100, Read::Number),
        height: side(20, Read::Number),
    };
    assert_eq!(
        sides.at_most(64),
        Sides {
            width: side(64, Read::Capped),
            height: side(20, Read::Number),
        }
    );
}

#[test]
fn a_side_past_either_end_is_a_refusal_and_past_the_most_is_said_first() {
    let sides = |width, height| Sides { width, height };
    let typed = side(60, Read::Number);
    let most = side(256, Read::Clamped(Past::Most));
    let least = side(1, Read::Clamped(Past::Least));
    assert_eq!(sides(typed, typed).past(), None);
    assert_eq!(
        sides(WORLD.default_side(), side(64, Read::Capped)).past(),
        None,
        "no number and the kill switch's cap make a world"
    );
    assert_eq!(sides(most, typed).past(), Some(Past::Most));
    assert_eq!(sides(typed, least).past(), Some(Past::Least));
    assert_eq!(sides(least, most).past(), Some(Past::Most));
    assert_eq!(sides(most, least).past(), Some(Past::Most));
    assert_eq!(
        sides(side(256, Read::Number), typed).past(),
        None,
        "256 typed is a side"
    );
    assert_eq!(
        sides(side(1, Read::Clamped(Past::Most)), typed).past(),
        Some(Past::Most),
        "the end comes from the read, not the number: a window whose most is 1"
    );
}

#[test]
fn only_a_square_in_the_limits_is_made_and_a_side_past_them_is_said_first() {
    let sides = |width, height| Sides { width, height };
    let typed = |cells| side(cells, Read::Number);
    assert_eq!(sides(typed(60), typed(60)).refusal(), None);
    assert_eq!(
        sides(typed(1), typed(1)).refusal(),
        None,
        "the least square"
    );
    assert_eq!(
        sides(typed(60), typed(200)).refusal(),
        Some(Refusal::Unequal)
    );
    assert_eq!(sides(typed(2), typed(1)).refusal(), Some(Refusal::Unequal));
    assert_eq!(
        sides(WORLD.default_side(), typed(64)).refusal(),
        None,
        "no number is the default side, which may square a typed one"
    );
    assert_eq!(
        sides(side(256, Read::Clamped(Past::Most)), typed(64)).refusal(),
        Some(Refusal::Past(Past::Most))
    );
    assert_eq!(
        sides(side(256, Read::Clamped(Past::Most)), typed(256)).refusal(),
        Some(Refusal::Past(Past::Most)),
        "a side past the limits makes nothing though both now read alike"
    );
}

#[test]
fn the_notes_name_what_was_not_taken_as_typed() {
    let typed = Sides {
        width: side(60, Read::Number),
        height: side(200, Read::Number),
    };
    assert_eq!(typed.notes(256), "");
    let odd = Sides {
        width: side(64, Read::Clamped(Past::Most)),
        height: side(16, Read::NotANumber),
    };
    assert_eq!(
        odd.notes(64),
        "; the width was past 1..64, so 64; the height was no number, so 16"
    );
    let capped = Sides {
        width: side(64, Read::Capped),
        height: side(20, Read::Number),
    };
    assert_eq!(
        capped.notes(256),
        "; the width kept to 64, as big maps are off for this run"
    );
    assert_eq!(Sides::text(60).as_bytes(), b"60");
    assert_eq!(Sides::both(typed.width).height, typed.width);
}
