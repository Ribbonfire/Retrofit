use std::collections::HashMap;

use retrofit_ugc::item::{Details, Item, RESULT_OK};

use super::*;

fn item(id: u64, title: &[u8], owner: u64, preview: &[u8]) -> Item {
    let details = Details {
        id,
        result: RESULT_OK,
        title,
        description: b"\0",
        owner,
        updated: 1_700_000_500,
        subscribed: 1_764_000_000,
        file_size: 0,
        votes_up: 12,
        votes_down: 3,
        score: 0.5,
    };
    Item::read(&details, preview, None).expect("an OK result")
}

fn found(items: Vec<Item>, unread: u32, counted: Option<u32>) -> Subscriptions {
    Subscriptions {
        total: u32::try_from(items.len()).expect("a test's count") + unread,
        items,
        unread,
        counted,
        listed_ms: 812,
        authors: HashMap::from([(7, "Ann\tLee".to_owned())]),
    }
}

#[test]
fn the_log_names_each_item_with_its_author_or_steam_id() {
    let items = vec![
        item(42, b"Retro hat\0", 7, b"https://example.invalid/p.png\0"),
        item(43, b"Line\nbreak\0", 8, b"\0"),
    ];
    assert_eq!(
        lines(&found(items, 0, Some(3))),
        [
            "workshop list: 2 subscribed item(s) in 812 ms; Steam counts 2 in the query, 3 subscribed",
            "  42 \"Retro hat\" by Ann Lee, subscribed 1764000000, updated 1700000500, +12 -3, preview",
            "  43 \"Line break\" by 8, subscribed 1764000000, updated 1700000500, +12 -3",
        ]
    );
}

#[test]
fn unreadable_results_an_empty_list_and_an_unknown_count_are_said() {
    assert_eq!(
        lines(&found(Vec::new(), 2, None)),
        [
            "workshop list: 0 subscribed item(s) in 812 ms, 2 unreadable; Steam counts 2 in the query, ? subscribed"
        ]
    );
}

#[test]
fn a_process_without_steam_says_so_once_and_reads_no_more() {
    // The only test that touches the process-wide state.
    let ((), lines) = log::capture::lines(|| {
        after_update();
        after_update();
    });
    assert_eq!(
        lines,
        ["workshop list: not read: steam_api64.dll is not loaded"]
    );
}
