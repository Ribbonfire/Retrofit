use super::*;
use crate::fake::Fake;

// Steps the listing one millisecond at a time until it stops waiting; returns the number of steps.
fn run(listing: &mut Listing, steam: &mut Fake) -> u64 {
    for now in 1..10_000 {
        if listing.step(steam, now) != Progress::Waiting {
            return now;
        }
    }
    panic!("the listing never ended");
}

fn ids(progress: &Progress<'_>) -> Vec<u64> {
    match progress {
        Progress::Done { items, .. } => items.iter().map(|item| item.id).collect(),
        other => panic!("not done: {other:?}"),
    }
}

#[test]
fn every_subscribed_item_comes_in_steams_order_over_pages_and_no_query_stays_open() {
    for count in [0, 1, 49, 50, 51, 100, 120] {
        let mut steam = Fake::with_items(count);
        steam.pending_polls = 2;
        let mut listing = Listing::start(&mut steam, 0);
        let _ = run(&mut listing, &mut steam);
        assert_eq!(
            ids(&listing.progress()),
            (1..=count).collect::<Vec<_>>(),
            "{count}"
        );
        assert!(steam.open.is_empty(), "{count}: {:?}", steam.open);
        let pages =
            u32::try_from(count.div_ceil(u64::from(PAGE_ITEMS)).max(1)).expect("a test's count");
        assert_eq!(
            steam.queries, pages,
            "{count}: a page past the last is never asked for"
        );
    }
}

#[test]
fn a_page_that_has_not_come_is_waited_for() {
    let mut steam = Fake::with_items(3);
    steam.pending_polls = 5;
    let mut listing = Listing::start(&mut steam, 0);
    for now in 1..=5 {
        assert_eq!(listing.step(&mut steam, now), Progress::Waiting);
    }
    assert_eq!(ids(&listing.step(&mut steam, 6)), [1, 2, 3]);
}

#[test]
fn a_page_unanswered_for_the_wait_fails_the_listing_and_frees_its_query() {
    let mut steam = Fake::with_items(3);
    steam.pending_polls = u32::MAX;
    let mut listing = Listing::start(&mut steam, 1000);
    assert_eq!(
        listing.step(&mut steam, 1000 + PAGE_WAIT_MS - 1),
        Progress::Waiting
    );
    assert_eq!(
        listing.step(&mut steam, 1000 + PAGE_WAIT_MS),
        Progress::Failed("page 1: no answer in 30 s")
    );
    assert!(steam.open.is_empty());
    assert_eq!(
        listing.step(&mut steam, 1000 + PAGE_WAIT_MS + 1),
        Progress::Failed("page 1: no answer in 30 s"),
        "a failed listing stays failed"
    );
}

#[test]
fn a_failed_second_page_fails_the_listing_and_frees_its_query() {
    let mut steam = Fake::with_items(75);
    steam.failing_pages = vec![2];
    let mut listing = Listing::start(&mut steam, 0);
    let _ = run(&mut listing, &mut steam);
    assert_eq!(
        listing.progress(),
        Progress::Failed("page 2: Steam's result 2")
    );
    assert!(steam.open.is_empty());
}

#[test]
fn a_refused_query_or_send_or_no_player_fails_at_once() {
    let mut steam = Fake::with_items(3);
    steam.refuse_query = true;
    assert_eq!(
        Listing::start(&mut steam, 0).progress(),
        Progress::Failed("page 1: Steam refused the query")
    );

    let mut steam = Fake::with_items(3);
    steam.refuse_send = true;
    assert_eq!(
        Listing::start(&mut steam, 0).progress(),
        Progress::Failed("page 1: Steam did not send the query")
    );
    assert!(steam.open.is_empty());

    let mut steam = Fake::with_items(3);
    steam.account = None;
    assert_eq!(
        Listing::start(&mut steam, 0).progress(),
        Progress::Failed("Steam has no player yet")
    );
}

#[test]
fn an_unreadable_result_is_counted_and_the_rest_come() {
    let mut steam = Fake::with_items(4);
    steam.unreadable = vec![2, 4];
    let mut listing = Listing::start(&mut steam, 0);
    let _ = run(&mut listing, &mut steam);
    assert_eq!(ids(&listing.progress()), [1, 3]);
    assert!(matches!(
        listing.progress(),
        Progress::Done { unread: 2, .. }
    ));
}

#[test]
fn the_listing_stops_at_the_last_page_it_may_read() {
    let count = u64::from(PAGE_ITEMS * (MAX_PAGES + 2));
    let mut steam = Fake::with_items(count);
    let mut listing = Listing::start(&mut steam, 0);
    let _ = run(&mut listing, &mut steam);
    assert_eq!(
        ids(&listing.progress()).len(),
        usize::try_from(PAGE_ITEMS * MAX_PAGES).expect("a test's count")
    );
    assert!(
        matches!(listing.progress(), Progress::Done { total, .. } if u64::from(total) == count),
        "the total says what was left unread"
    );
    assert!(steam.open.is_empty());
}

#[test]
fn a_short_page_does_not_end_the_listing_while_the_total_says_more() {
    let mut steam = Fake::with_items(120);
    steam.short_pages = vec![1];
    let mut listing = Listing::start(&mut steam, 0);
    let _ = run(&mut listing, &mut steam);
    let expected: Vec<u64> = (1..=49).chain(51..=120).collect();
    assert_eq!(ids(&listing.progress()), expected);
    assert_eq!(steam.queries, 3);
}

#[test]
fn a_total_counting_more_than_steam_gives_costs_one_empty_page() {
    let mut steam = Fake::with_items(30);
    steam.phantom = 60;
    let mut listing = Listing::start(&mut steam, 0);
    let _ = run(&mut listing, &mut steam);
    assert_eq!(
        listing.progress(),
        Progress::Done {
            items: &steam.subscribed,
            unread: 0,
            total: 90,
        }
    );
    assert_eq!(steam.queries, 2);
    assert!(steam.open.is_empty());
}

#[test]
fn a_page_counting_more_than_a_page_holds_fails_the_listing_and_frees_its_query() {
    let mut steam = Fake::with_items(75);
    steam.overfull_pages = vec![2];
    let mut listing = Listing::start(&mut steam, 0);
    let _ = run(&mut listing, &mut steam);
    assert_eq!(
        listing.progress(),
        Progress::Failed("page 2: Steam counted 51 results on a page of 50")
    );
    assert!(steam.open.is_empty());
}
