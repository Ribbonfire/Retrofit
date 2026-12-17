use super::*;
use crate::fake::Fake;

// Steps the reading one millisecond at a time from 1 ms until it stops waiting; returns the time it finished.
fn run(reading: &mut Reading, steam: &mut Fake) -> u64 {
    for now in 1..=2 * NAMES_WAIT_MS {
        if reading.step(steam, now) != Read::Waiting {
            return now;
        }
    }
    panic!("the reading never ended");
}

fn done(reading: &Reading) -> &Subscriptions {
    match reading.progress() {
        Read::Done(found) => found,
        other => panic!("not done: {other:?}"),
    }
}

#[test]
fn the_reading_ends_as_soon_as_every_author_is_named() {
    let mut steam = Fake::with_items(3);
    steam.names.insert(1001, ("Ann".to_owned(), 0));
    steam.names.insert(1002, ("Bo".to_owned(), 1));
    steam.names.insert(1003, ("Cy".to_owned(), 0));
    steam.counted = Some(3);
    let mut reading = Reading::start(&mut steam, HashMap::new(), 0);
    let ended = run(&mut reading, &mut steam);
    let found = done(&reading);
    // Names are first requested one step after the listing ends; Bo's is requested again ASK_AGAIN_MS later.
    assert_eq!(ended, found.listed_ms + 1 + crate::names::ASK_AGAIN_MS);
    assert_eq!(
        found.authors,
        HashMap::from([
            (1001, "Ann".to_owned()),
            (1002, "Bo".to_owned()),
            (1003, "Cy".to_owned()),
        ])
    );
    assert_eq!(
        found.items.iter().map(|item| item.id).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert_eq!((found.unread, found.total, found.counted), (0, 3, Some(3)));
}

#[test]
fn an_author_steam_never_names_is_left_out_after_the_wait() {
    let mut steam = Fake::with_items(2);
    steam.names.insert(1001, ("Ann".to_owned(), 0));
    let mut reading = Reading::start(&mut steam, HashMap::new(), 0);
    let ended = run(&mut reading, &mut steam);
    let found = done(&reading);
    assert_eq!(ended, found.listed_ms + NAMES_WAIT_MS);
    assert_eq!(found.authors, HashMap::from([(1001, "Ann".to_owned())]));
    assert_eq!(found.counted, None);
}

#[test]
fn a_reading_after_another_keeps_its_names_and_waits_less_for_the_rest() {
    let mut steam = Fake::with_items(2);
    let known = HashMap::from([(1001, "Ann".to_owned())]);
    let mut reading = Reading::start(&mut steam, known.clone(), 0);
    let ended = run(&mut reading, &mut steam);
    let found = done(&reading);
    assert_eq!(ended, found.listed_ms + NAMES_WAIT_AGAIN_MS);
    assert_eq!(found.authors, known);
}

#[test]
fn an_empty_list_needs_no_names() {
    let mut steam = Fake::with_items(0);
    let mut reading = Reading::start(&mut steam, HashMap::new(), 0);
    let ended = run(&mut reading, &mut steam);
    assert_eq!(ended, done(&reading).listed_ms + 1);
    assert!(done(&reading).items.is_empty());
}

#[test]
fn a_failed_listing_fails_the_reading_and_it_stays_failed() {
    let mut steam = Fake::with_items(3);
    steam.refuse_query = true;
    let mut reading = Reading::start(&mut steam, HashMap::new(), 0);
    assert_eq!(
        reading.step(&mut steam, 1),
        Read::Failed("page 1: Steam refused the query")
    );
    assert_eq!(
        reading.step(&mut steam, 2),
        Read::Failed("page 1: Steam refused the query")
    );
}
