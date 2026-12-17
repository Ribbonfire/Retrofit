use retrofit_ugc::fake::Fake;

use super::*;

/// A fake with `count` subscribed items whose authors' names Steam already has, so a reading ends with its listing.
/// The wait for names (`NAMES_WAIT_MS`) is covered by the reading's own tests.
fn named(count: u64) -> Fake {
    let mut fake = Fake::with_items(count);
    for item in &fake.subscribed {
        fake.names
            .insert(item.owner, (format!("Author {}", item.owner), 0));
    }
    fake
}

/// A service over `fake`, stepped until its list is in, and the lines it logged.
fn listed(fake: Fake) -> (Service<Fake>, Vec<String>) {
    let mut service = Service::new(fake);
    let mut lines = Vec::new();
    for now in 0..50 {
        lines.extend(service.step(now));
        if matches!(service.snapshot().listing, Listing::Ready(_)) {
            return (service, lines);
        }
    }
    panic!("no list in 50 steps: {:?}", service.snapshot().listing);
}

fn ids(service: &Service<Fake>) -> Vec<u64> {
    match service.snapshot().listing {
        Listing::Ready(found) => found.items.iter().map(|item| item.id).collect(),
        other => panic!("no list: {other:?}"),
    }
}

/// Steps the service `count` times from `from` on, collecting its lines.
fn steps(service: &mut Service<Fake>, from: u64, count: u64) -> Vec<String> {
    (from..from + count)
        .flat_map(|now| service.step(now))
        .collect()
}

#[test]
fn the_list_is_read_once_and_said_once() {
    let (mut service, lines) = listed(named(3));
    assert_eq!(ids(&service), [1, 2, 3]);
    assert!(
        lines[0].starts_with("workshop list: 3 subscribed item(s)"),
        "{lines:?}"
    );
    assert!(steps(&mut service, 100, 5).is_empty());
}

#[test]
fn a_failed_list_says_why_and_a_reread_reads_it_again_without_saying_it_twice() {
    let mut fake = named(2);
    fake.refuse_query = true;
    let mut service = Service::new(fake);
    let lines = steps(&mut service, 0, 3);
    assert!(
        matches!(service.snapshot().listing, Listing::Failed(_)),
        "{lines:?}"
    );
    assert!(
        lines[0].starts_with("workshop list: failed after"),
        "{lines:?}"
    );
    assert!(
        steps(&mut service, 10, 3).is_empty(),
        "a failure stays until asked"
    );
    service.steam.refuse_query = false;
    assert!(service.ask(Ask::Reread, 20).is_empty());
    let lines = steps(&mut service, 21, 10);
    assert_eq!(ids(&service), [1, 2]);
    assert!(
        lines[0].starts_with("workshop list: 2 subscribed item(s)"),
        "{lines:?}"
    );
}

#[test]
fn a_list_that_fails_with_a_reread_waiting_is_still_being_read() {
    let mut fake = named(1);
    fake.refuse_query = true;
    let mut service = Service::new(fake);
    service.reading = Some((Reading::start(&mut service.steam, HashMap::new(), 0), 0));
    let _ = service.ask(Ask::Reread, 0);
    let lines = service.step(1);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(matches!(service.snapshot().listing, Listing::Reading));
}

#[test]
fn a_reread_keeps_the_list_in_hand_until_the_new_one_is_there() {
    let (mut service, _) = listed(named(2));
    service.steam.subscribed = named(3).subscribed;
    service.steam.names = named(3).names;
    assert!(service.ask(Ask::Reread, 60).is_empty());
    assert_eq!(ids(&service), [1, 2]);
    assert!(
        steps(&mut service, 61, 10).is_empty(),
        "only the first is said"
    );
    assert_eq!(ids(&service), [1, 2, 3]);

    service.steam.refuse_query = true;
    service.ask(Ask::Reread, 80);
    let lines = steps(&mut service, 81, 5);
    assert!(lines[0].starts_with("workshop list: failed"), "{lines:?}");
    assert_eq!(ids(&service), [1, 2, 3], "a failure leaves it");
}

#[test]
fn a_list_older_than_an_unsubscribe_does_not_bring_the_item_back_and_a_new_subscription_does() {
    let (mut service, _) = listed(named(3));
    let before = service.steam.subscribed.clone();
    service.ask(Ask::Unsubscribe(2), 100);
    steps(&mut service, 101, 2);
    service.steam.subscribed = before;
    service.ask(Ask::Reread, 110);
    steps(&mut service, 111, 10);
    assert_eq!(ids(&service), [1, 3]);

    let again = (service.steam.subscribed.iter_mut()).find(|item| item.id == 2);
    again.expect("item 2").subscribed += 60;
    service.ask(Ask::Reread, 130);
    steps(&mut service, 131, 10);
    assert_eq!(ids(&service), [1, 2, 3]);
}

#[test]
fn a_vote_cast_before_steam_says_the_old_one_stands() {
    let mut fake = named(1);
    fake.pending_polls = 3;
    let (mut service, _) = listed(fake);
    service.ask(Ask::Vote(1), 100);
    service.steam.pending_polls = 0;
    service.ask(Ask::SetVote(1, true), 101);
    steps(&mut service, 102, 8);
    assert_eq!(service.snapshot().votes.get(&1), Some(&Some(true)));
}

#[test]
fn a_vote_is_asked_once_and_kept() {
    let mut fake = named(2);
    fake.pending_polls = 2;
    fake.votes.insert(
        2,
        Vote {
            up: false,
            down: true,
        },
    );
    let (mut service, _) = listed(fake);
    service.ask(Ask::Vote(1), 100);
    service.ask(Ask::Vote(2), 100);
    service.ask(Ask::Vote(2), 101);
    assert_eq!(
        service.snapshot().busy,
        Vec::<u64>::new(),
        "asking a vote is not busy"
    );
    steps(&mut service, 102, 5);
    let votes = service.snapshot().votes;
    assert_eq!(votes.get(&1), Some(&None));
    assert_eq!(votes.get(&2), Some(&Some(false)));
    service.ask(Ask::Vote(2), 200);
    assert!(
        service.requests.is_empty(),
        "a known vote is not asked again"
    );
}

#[test]
fn a_new_vote_is_busy_until_steam_takes_it_then_kept_and_said() {
    let mut fake = named(1);
    fake.pending_polls = 1;
    let (mut service, _) = listed(fake);
    service.ask(Ask::SetVote(1, true), 100);
    service.ask(Ask::SetVote(1, false), 100);
    assert_eq!(service.snapshot().busy, [1], "one vote in flight at a time");
    let lines = steps(&mut service, 101, 3);
    assert_eq!(lines, ["workshop: voted up on item 1"]);
    let snapshot = service.snapshot();
    assert_eq!(snapshot.votes.get(&1), Some(&Some(true)));
    assert!(snapshot.busy.is_empty());
    service.ask(Ask::SetVote(1, true), 200);
    assert!(service.requests.is_empty(), "the vote it has already");
}

#[test]
fn an_unsubscribe_takes_the_item_off_the_list_once_steam_takes_it() {
    let (mut service, _) = listed(named(3));
    service.ask(Ask::Unsubscribe(2), 100);
    service.ask(Ask::Unsubscribe(2), 100);
    assert_eq!(service.requests.len(), 1);
    let lines = steps(&mut service, 101, 2);
    assert_eq!(
        lines,
        ["workshop: unsubscribed from item 2; Steam removes its files after the game quits"]
    );
    assert_eq!(ids(&service), [1, 3]);
}

#[test]
fn a_failed_vote_or_unsubscribe_leaves_a_note_that_the_next_ask_clears() {
    let mut fake = named(2);
    fake.failing_items = vec![1];
    let (mut service, _) = listed(fake);
    service.ask(Ask::Unsubscribe(1), 100);
    let lines = steps(&mut service, 101, 2);
    assert_eq!(lines, ["workshop: Steam's result 2"]);
    assert_eq!(
        service.snapshot().note.as_deref(),
        Some("The unsubscribe did not go through: Steam's result 2")
    );
    assert_eq!(ids(&service), [1, 2], "still subscribed");
    service.ask(Ask::Vote(2), 110);
    assert_eq!(service.snapshot().note, None);
    service.ask(Ask::SetVote(1, false), 120);
    steps(&mut service, 121, 2);
    assert_eq!(
        service.snapshot().note.as_deref(),
        Some("The vote did not go through: Steam's result 2")
    );
}

#[test]
fn a_refused_request_says_so_and_a_refused_vote_ask_leaves_no_note() {
    let mut fake = named(1);
    fake.refuse_requests = true;
    let (mut service, _) = listed(fake);
    let lines = service.ask(Ask::Vote(1), 100);
    assert_eq!(lines, ["workshop: Steam refused the request about item 1"]);
    assert_eq!(service.snapshot().note, None);
    service.ask(Ask::SetVote(1, true), 100);
    assert_eq!(
        service.snapshot().note.as_deref(),
        Some("Steam refused it: Steam refused the request about item 1")
    );
}

#[test]
fn pages_open_in_the_overlay_only_while_it_is_on() {
    let (mut service, _) = listed(named(1));
    service.ask(Ask::OpenWorkshop, 100);
    service.ask(Ask::OpenItem(1), 100);
    assert!(service.steam.opened.is_empty());
    assert_eq!(service.snapshot().note.as_deref(), Some(OVERLAY_OFF));
    service.steam.overlay = true;
    service.ask(Ask::OpenWorkshop, 101);
    service.ask(Ask::OpenItem(1), 101);
    assert_eq!(
        service.steam.opened,
        [WORKSHOP_URL.to_owned(), steam::item_url(1)]
    );
    assert_eq!(service.snapshot().note, None);
}
