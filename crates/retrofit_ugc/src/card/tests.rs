use super::*;
use crate::fake::item;

#[test]
fn a_date_is_the_utc_day_across_month_year_and_leap_day_edges() {
    let cases = [
        (0, "1970-01-01"),
        (86_399, "1970-01-01"),
        (86_400, "1970-01-02"),
        (951_782_400, "2000-02-29"),
        (1_709_164_800, "2024-02-29"),
        (1_735_689_599, "2024-12-31"),
        (1_735_689_600, "2025-01-01"),
        (1_796_256_000, "2026-12-03"),
        (u32::MAX, "2106-02-07"),
    ];
    for (unix, said) in cases {
        assert_eq!(date(unix), said, "{unix}");
    }
}

#[test]
fn a_size_is_bytes_below_a_kb_and_else_the_largest_unit_rounded_down() {
    let cases = [
        (0, "0 B"),
        (1_023, "1023 B"),
        (1_024, "1.0 KB"),
        (1_535, "1.4 KB"),
        (1_048_575, "1023.9 KB"),
        (1_048_576, "1.0 MB"),
        (3_984_588, "3.7 MB"),
        (1_073_741_824, "1.0 GB"),
        (5 * 1_099_511_627_776, "5120.0 GB"),
        (u64::MAX, "17179869183.9 GB"),
    ];
    for (bytes, said) in cases {
        assert_eq!(size(bytes), said, "{bytes}");
    }
}

#[test]
fn a_count_sets_its_thousands_apart() {
    let cases = [
        (0, "0"),
        (999, "999"),
        (1_000, "1,000"),
        (12_480, "12,480"),
        (123_456, "123,456"),
        (1_234_567, "1,234,567"),
        (u64::MAX, "18,446,744,073,709,551,615"),
    ];
    for (count, said) in cases {
        assert_eq!(grouped(count), said);
    }
}

#[test]
fn the_rating_is_the_up_votes_share_rounded_and_none_without_votes() {
    let rated = |up, down| Item {
        votes_up: up,
        votes_down: down,
        ..item(1)
    };
    assert_eq!(rating(&rated(0, 0)), NONE);
    assert_eq!(rating(&rated(96, 4)), "96%");
    assert_eq!(rating(&rated(1, 2)), "33%");
    assert_eq!(rating(&rated(2, 1)), "67%");
    assert_eq!(rating(&rated(1, 199)), "1%", "half a per cent rounds up");
    assert_eq!(rating(&rated(0, 5)), "0%");
    assert_eq!(rating(&rated(u32::MAX, u32::MAX)), "50%");
}

#[test]
fn subscribers_are_grouped_or_none() {
    assert_eq!(subscribers(&item(1)), NONE);
    let counted = Item {
        subscriptions: Some(12_480),
        ..item(1)
    };
    assert_eq!(subscribers(&counted), "12,480");
}

#[test]
fn bbcode_tags_are_dropped_a_list_item_gets_a_dash_and_other_brackets_stay() {
    let cases = [
        ("", ""),
        ("plain words", "plain words"),
        (
            "[h1]Space suit[/h1]\r\n[b]Helmet[/b] and boots",
            "Space suit Helmet and boots",
        ),
        (
            "See [url=https://example.com/a?b=c]the page[/url].",
            "See the page .",
        ),
        ("[list][*]one[*]two[/list]", "- one - two"),
        ("Size [1/2] scale", "Size [1/2] scale"),
        ("a [ b ] c", "a [ b ] c"),
        ("[] and [/]", "[] and [/]"),
        ("unclosed [b tag", "unclosed [b tag"),
        ("[B]Caps[/B] [img]x.png[/img]", "Caps x.png"),
        ("[quote=Ann]hi[/quote]", "hi"),
    ];
    for (description, said) in cases {
        assert_eq!(plain(description), said, "{description:?}");
    }
}

#[test]
fn text_wraps_at_words_within_the_width_and_the_lines() {
    assert_eq!(wrap("", 10, 3), Vec::<String>::new());
    assert_eq!(wrap("one two three", 10, 3), ["one two", "three"]);
    assert_eq!(wrap("one two", 7, 3), ["one two"], "a line exactly full");
    assert_eq!(wrap("abcdefghijkl", 5, 3), ["abcde", "fghij", "kl"]);
    assert_eq!(wrap("aa bb cc dd ee ff", 5, 2), ["aa bb", "cc..."]);
    assert_eq!(
        wrap("alpha beta gamma delta", 11, 1),
        ["alpha..."],
        "the ellipsis takes the line's last room"
    );
    assert_eq!(wrap("one two", 10, 0), Vec::<String>::new());
    assert_eq!(
        wrap("ïëéü ñõ", 4, 2),
        ["ïëéü", "ñõ"],
        "characters, not bytes"
    );
    assert_eq!(
        wrap("漢字漢字漢字", 5, 3),
        ["漢字", "漢字", "漢字"],
        "a wide character takes two columns"
    );
    assert_eq!(wrap("漢字 漢字 漢字", 9, 1), ["漢字..."]);
    assert_eq!(wrap("한국어", 1, 2), ["한", "..."], "never an endless cut");
    for (width, lines) in [(1, 1), (3, 2), (8, 4), (20, 3)] {
        for line in wrap(
            "The quick brown fox jumps over the lazy dog again",
            width,
            lines,
        ) {
            assert!(line.chars().count() <= width.max(3), "{width}: {line:?}");
        }
    }
}
