use super::*;
use crate::fake::item;

fn ids(items: &[&Item]) -> Vec<u64> {
    items.iter().map(|item| item.id).collect()
}

fn titled(id: u64, title: &str) -> Item {
    Item {
        title: title.to_owned(),
        ..item(id)
    }
}

#[test]
fn the_menu_lists_every_order_once_with_subscribed_first_and_the_default() {
    assert_eq!(Sort::ALL[0], Sort::default());
    for (index, sort) in Sort::ALL.iter().enumerate() {
        assert!(!Sort::ALL[..index].contains(sort));
        assert!(!sort.label().is_empty());
        assert_eq!(sort.note(), sort.note().to_uppercase());
    }
}

#[test]
fn an_empty_search_finds_every_item_and_a_search_matches_title_or_named_author_in_any_case() {
    let items = [
        titled(1, "Space Mechanic Outfit"),
        titled(2, "Nextbots"),
        titled(3, "Seats and Tech"),
    ];
    let authors = HashMap::from([(1002, "MECHANIX".to_owned())]);
    assert_eq!(
        ids(&shown(&items, &authors, "", Sort::Subscribed)),
        [1, 2, 3]
    );
    assert_eq!(
        ids(&shown(&items, &authors, "mechani", Sort::Subscribed)),
        [1, 2]
    );
    assert_eq!(ids(&shown(&items, &authors, "tech", Sort::Subscribed)), [3]);
    assert!(
        shown(&items, &authors, "1003", Sort::Subscribed).is_empty(),
        "an unnamed author is not his id"
    );
    assert!(shown(&items, &authors, "nothing like it", Sort::Subscribed).is_empty());
}

#[test]
fn each_order_sorts_by_its_field_and_ties_keep_steams_order() {
    let mut items: Vec<Item> = (1..=4).map(item).collect();
    for (item, (subscribed, updated, subscriptions)) in items.iter_mut().zip([
        (40, 10, Some(5)),
        (40, 30, None),
        (90, 20, Some(500)),
        (10, 30, Some(5)),
    ]) {
        item.subscribed = subscribed;
        item.updated = updated;
        item.subscriptions = subscriptions;
    }
    let none = HashMap::new();
    assert_eq!(
        ids(&shown(&items, &none, "", Sort::Subscribed)),
        [3, 1, 2, 4]
    );
    assert_eq!(
        ids(&shown(&items, &none, "", Sort::RecentlyUpdated)),
        [2, 4, 3, 1]
    );
    assert_eq!(
        ids(&shown(&items, &none, "", Sort::MostPopular)),
        [3, 1, 4, 2],
        "an item with no count goes last"
    );
}

#[test]
fn top_rated_puts_the_higher_score_first_then_more_votes_and_unvoted_items_last() {
    let mut items: Vec<Item> = (1..=4).map(item).collect();
    for (item, (score, up, down)) in items.iter_mut().zip([
        (0.9, 9, 1),
        (0.9, 90, 10),
        (0.95, 0, 0),
        (0.5, u32::MAX, u32::MAX),
    ]) {
        item.score = score;
        item.votes_up = up;
        item.votes_down = down;
    }
    assert_eq!(
        ids(&shown(&items, &HashMap::new(), "", Sort::TopRated)),
        [2, 1, 4, 3]
    );
}

#[test]
fn by_name_ignores_case_and_ties_keep_steams_order() {
    let items = [
        titled(1, "bravo"),
        titled(2, "Alpha"),
        titled(3, "alpha"),
        titled(4, "Charlie"),
    ];
    assert_eq!(
        ids(&shown(&items, &HashMap::new(), "", Sort::Name)),
        [2, 3, 1, 4]
    );
}

#[test]
fn ago_says_each_unit_from_its_first_second_singular_and_plural() {
    let now = 2_000_000_000;
    let cases = [
        (0, "just now"),
        (59, "just now"),
        (60, "1 minute ago"),
        (3_599, "59 minutes ago"),
        (3_600, "1 hour ago"),
        (7_200, "2 hours ago"),
        (DAY - 1, "23 hours ago"),
        (DAY, "1 day ago"),
        (6 * DAY, "6 days ago"),
        (WEEK, "1 week ago"),
        (29 * DAY, "4 weeks ago"),
        (MONTH, "1 month ago"),
        (364 * DAY, "12 months ago"),
        (YEAR, "1 year ago"),
        (3 * YEAR, "3 years ago"),
    ];
    for (past, said) in cases {
        assert_eq!(ago(now - past, now), said, "{past} s");
    }
    assert_eq!(ago(now + 100, now), "just now", "a time after now");
}

#[test]
fn a_short_count_is_whole_below_a_thousand_and_never_rounds_up() {
    let cases = [
        (0, "0"),
        (999, "999"),
        (1_000, "1.0K"),
        (1_940, "1.9K"),
        (12_480, "12.4K"),
        (999_999, "999.9K"),
        (1_000_000, "1.0M"),
        (48_960_000, "48.9M"),
        (u64::MAX, "18446744073709.5M"),
    ];
    for (count, said) in cases {
        assert_eq!(short_count(count), said, "{count}");
    }
}
