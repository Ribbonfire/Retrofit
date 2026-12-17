use super::*;
use crate::hooks::mods_menu::fixtures::{NOW, failed, ready, titled};

fn ask(picked: Option<u64>) -> Ask<'static> {
    Ask {
        query: "",
        sort: Sort::Subscribed,
        picked,
        confirming: None,
        now: NOW,
    }
}

#[test]
fn a_list_gives_its_rows_its_count_and_order_in_the_note_and_the_picked_items_card() {
    let shown = view(&ready(3), &ask(Some(2)), |id| id == 3);
    assert_eq!(shown.note, "3 SUBSCRIBED | NEWEST SUBSCRIPTIONS FIRST");
    assert_eq!(shown.message, None);
    let titles: Vec<&str> = shown.rows.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(titles, ["Mod 1", "Mod 2", "Mod 3"]);
    assert_eq!(shown.rows[0].by, "Kestrel");
    assert!(shown.rows[2].skin);
    let card = shown.card.expect("a card");
    assert_eq!(card.card.id, 2);
    assert_eq!(card.vote, None, "not said yet");
    assert!(!card.busy && !card.confirming);
}

#[test]
fn a_search_counts_what_it_found_and_one_that_finds_nothing_says_so() {
    let found = view(
        &ready(12),
        &Ask {
            query: "mod 1",
            ..ask(None)
        },
        |_| false,
    );
    assert_eq!(found.note, "4 FOUND | 12 SUBSCRIBED", "1, 10, 11 and 12");
    let none = view(
        &ready(3),
        &Ask {
            query: "zzz",
            ..ask(Some(1))
        },
        |_| false,
    );
    assert_eq!(none.message.as_deref(), Some(NONE_FOUND));
    assert!(none.rows.is_empty() && none.card.is_none());
}

#[test]
fn no_subscriptions_reading_and_offline_each_say_so_in_place_of_the_rows() {
    let empty = view(&ready(0), &ask(None), |_| false);
    assert_eq!(empty.note, "0 SUBSCRIBED | NEWEST SUBSCRIPTIONS FIRST");
    assert_eq!(empty.message.as_deref(), Some(NONE_SUBSCRIBED));
    assert!(!empty.retry);
    let reading = view(&Snapshot::default(), &ask(None), |_| false);
    assert_eq!((reading.note.as_str(), reading.retry), ("READING", false));
    assert_eq!(reading.message.as_deref(), Some(READING));
    let offline = view(&failed(), &ask(Some(1)), |_| false);
    assert_eq!(offline.note, "OFFLINE");
    assert_eq!(
        offline.message.as_deref(),
        Some("Steam gave no list: timed out")
    );
    assert!(offline.retry && offline.card.is_none());
}

#[test]
fn the_card_carries_the_vote_whether_it_is_busy_and_its_unsubscribe_waiting_to_be_confirmed() {
    let mut snapshot = ready(2);
    snapshot.votes.insert(1, Some(false));
    snapshot.busy.push(1);
    let card = view(
        &snapshot,
        &Ask {
            confirming: Some(1),
            ..ask(Some(1))
        },
        |_| false,
    )
    .card
    .expect("a card");
    assert_eq!(card.vote, Some(Some(false)));
    assert!(card.busy && card.confirming);
    let other = view(
        &snapshot,
        &Ask {
            confirming: Some(1),
            ..ask(Some(2))
        },
        |_| false,
    )
    .card
    .expect("a card");
    assert!(!other.confirming && !other.busy, "another item's");
    assert_eq!(other.vote, None);
}

#[test]
fn a_long_title_is_cut_to_the_cards_line_with_an_ellipsis() {
    let snapshot = titled(
        ready(1),
        "A very long title that never fits on the card's line",
    );
    let card = view(&snapshot, &ask(Some(1)), |_| false)
        .card
        .expect("a card");
    assert!(
        card.card.title.chars().count() <= TITLE_CHARS,
        "{}",
        card.card.title
    );
    assert!(card.card.title.ends_with("..."), "{}", card.card.title);
}

#[test]
fn a_rows_title_is_cut_shorter_beside_a_skin_tag() {
    let snapshot = titled(ready(2), "Mod with a title long enough to need cutting");
    let shown = view(&snapshot, &ask(None), |id| id == 2);
    let lengths: Vec<usize> = shown
        .rows
        .iter()
        .map(|row| row.title.chars().count())
        .collect();
    assert!(
        lengths[0] <= ROW_TITLE_CHARS && lengths[0] > SKIN_ROW_TITLE_CHARS,
        "{lengths:?}"
    );
    assert!(lengths[1] <= SKIN_ROW_TITLE_CHARS, "{lengths:?}");
}
