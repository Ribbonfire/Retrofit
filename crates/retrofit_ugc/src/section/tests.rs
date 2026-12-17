use std::collections::HashMap;

use super::*;
use crate::fake::item;

const NOW: u32 = 1_796_256_000;
const DAY: u32 = 86_400;

fn found() -> Subscriptions {
    let mut items: Vec<Item> = (1..=3).map(item).collect();
    for (item, (title, subscribed, updated, subscriptions, up, down)) in items.iter_mut().zip([
        (
            "Space Mechanic Outfit",
            NOW - 2 * DAY,
            NOW - 5 * DAY,
            Some(12_480),
            96,
            4,
        ),
        ("Nextbots", NOW - 14 * DAY, NOW - DAY, Some(48_900), 0, 0),
        ("Seats", NOW - 90 * DAY, NOW - 200 * DAY, None, 1, 1),
    ]) {
        item.title = title.to_owned();
        item.subscribed = subscribed;
        item.updated = updated;
        item.subscriptions = subscriptions;
        item.votes_up = up;
        item.votes_down = down;
    }
    items[0].file_size = 3_984_588;
    items[0].description = "[h1]A suit[/h1] with a helmet and boots".to_owned();
    Subscriptions {
        items,
        unread: 0,
        total: 3,
        counted: Some(3),
        listed_ms: 0,
        authors: HashMap::from([(1001, "Kestrel".to_owned()), (1002, "mozul".to_owned())]),
    }
}

fn ask(sort: Sort, picked: Option<u64>) -> Ask<'static> {
    Ask {
        query: "",
        sort,
        picked,
        now: NOW,
        description: (12, 2),
    }
}

fn rights(section: &Section) -> Vec<(u64, &str)> {
    section
        .rows
        .iter()
        .map(|row| (row.id, row.right.as_str()))
        .collect()
}

#[test]
fn the_rows_say_who_made_each_item_and_when_the_player_subscribed() {
    let section = super::section(&found(), &ask(Sort::Subscribed, None), |id| id == 1);
    assert_eq!(section.count, "3 SUBSCRIBED");
    assert_eq!(section.note, "NEWEST SUBSCRIPTIONS FIRST");
    let row = &section.rows[0];
    assert_eq!(
        (row.title.as_str(), row.by.as_str(), row.skin, row.picked),
        ("Space Mechanic Outfit", "Kestrel", true, false)
    );
    assert_eq!(
        section.rows[2].by, "1003",
        "an author Steam did not name, by his Steam ID"
    );
    assert!(!section.rows[1].skin);
    assert_eq!(
        rights(&section),
        [(1, "2 days ago"), (2, "2 weeks ago"), (3, "3 months ago")]
    );
    assert_eq!(section.card, None, "nothing picked");
}

#[test]
fn each_order_says_what_it_sorts_by_on_the_right() {
    let found = found();
    let said = |sort| {
        rights(&super::section(&found, &ask(sort, None), |_| false))
            .into_iter()
            .map(|(id, right)| (id, right.to_owned()))
            .collect::<Vec<_>>()
    };
    let owned = |pairs: &[(u64, &str)]| {
        pairs
            .iter()
            .map(|&(id, right)| (id, right.to_owned()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        said(Sort::MostPopular),
        owned(&[(2, "48.9K"), (1, "12.4K"), (3, "-")])
    );
    assert_eq!(
        said(Sort::TopRated),
        owned(&[(1, "96%"), (3, "50%"), (2, "-")])
    );
    assert_eq!(
        said(Sort::RecentlyUpdated),
        owned(&[(2, "1 day ago"), (1, "5 days ago"), (3, "6 months ago")])
    );
    assert_eq!(
        said(Sort::Name),
        owned(&[(2, "2 weeks ago"), (3, "3 months ago"), (1, "2 days ago")])
    );
}

#[test]
fn the_picked_item_gets_its_card_while_the_search_finds_it() {
    let found = found();
    let section = super::section(&found, &ask(Sort::Subscribed, Some(1)), |id| id == 1);
    assert!(section.rows[0].picked);
    assert_eq!(
        section.card,
        Some(Card {
            id: 1,
            title: "Space Mechanic Outfit".to_owned(),
            by: "Kestrel".to_owned(),
            skin: true,
            subscribed: "2026-12-01".to_owned(),
            updated: "2026-11-28".to_owned(),
            size: "3.7 MB".to_owned(),
            subscribers: "12,480".to_owned(),
            rating: "96%".to_owned(),
            description: vec!["A suit with".to_owned(), "a helmet...".to_owned()],
            preview_url: None,
        })
    );
    let searched = Ask {
        query: "mozul",
        ..ask(Sort::Subscribed, Some(1))
    };
    let section = super::section(&found, &searched, |_| false);
    assert_eq!(
        section.rows.iter().map(|row| row.id).collect::<Vec<_>>(),
        [2]
    );
    assert!(!section.rows[0].picked);
    assert_eq!(section.card, None, "the picked item is not shown");
    assert_eq!(
        section.count, "3 SUBSCRIBED",
        "the count is every item read"
    );
}

#[test]
fn an_empty_reading_has_no_rows_and_no_card() {
    let empty = Subscriptions {
        items: Vec::new(),
        ..found()
    };
    let section = super::section(&empty, &ask(Sort::Subscribed, Some(1)), |_| true);
    assert_eq!(section.count, "0 SUBSCRIBED");
    assert!(section.rows.is_empty());
    assert_eq!(section.card, None);
}
