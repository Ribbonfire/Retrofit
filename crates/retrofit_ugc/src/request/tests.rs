use super::*;
use crate::fake::Fake;

fn answer(steam: &mut Fake, request: &Request) -> Polled<Answer> {
    for now in 0..ANSWER_WAIT_MS {
        match request.poll(steam, now) {
            Polled::Pending => {}
            other => return other,
        }
    }
    Polled::Pending
}

#[test]
fn the_players_vote_is_read() {
    let mut steam = Fake::with_items(1);
    steam.pending_polls = 3;
    let vote = Vote {
        up: true,
        down: false,
    };
    steam.votes.insert(1, vote);
    let request = Request::send(&mut steam, 1, Kind::GetVote, 0).expect("sent");
    assert_eq!(request.poll(&mut steam, 0), Polled::Pending);
    assert_eq!(
        answer(&mut steam, &request),
        Polled::Done(Answer::Vote(vote))
    );
}

#[test]
fn a_new_vote_is_cast_and_then_read_back() {
    let mut steam = Fake::with_items(1);
    for up in [true, false] {
        let set = Request::send(&mut steam, 1, Kind::SetVote { up }, 0).expect("sent");
        assert_eq!(answer(&mut steam, &set), Polled::Done(Answer::Done));
        let get = Request::send(&mut steam, 1, Kind::GetVote, 0).expect("sent");
        assert_eq!(
            answer(&mut steam, &get),
            Polled::Done(Answer::Vote(Vote { up, down: !up }))
        );
    }
}

#[test]
fn an_unsubscribe_goes_through_as_an_unsubscribe() {
    let mut steam = Fake::with_items(2);
    let request = Request::send(&mut steam, 1, Kind::Unsubscribe, 0).expect("sent");
    assert_eq!(answer(&mut steam, &request), Polled::Done(Answer::Done));
    assert_eq!(
        steam
            .subscribed
            .iter()
            .map(|item| item.id)
            .collect::<Vec<_>>(),
        [2]
    );
}

#[test]
fn a_failed_answer_is_passed_on() {
    let mut steam = Fake::with_items(1);
    steam.failing_items = vec![1];
    for kind in [Kind::GetVote, Kind::SetVote { up: true }, Kind::Unsubscribe] {
        let request = Request::send(&mut steam, 1, kind, 0).expect("sent");
        assert_eq!(
            answer(&mut steam, &request),
            Polled::Failed("Steam's result 2".to_owned()),
            "{kind:?}"
        );
    }
}

#[test]
fn an_answer_that_does_not_come_fails_after_the_wait() {
    let mut steam = Fake::with_items(1);
    steam.pending_polls = u32::MAX;
    let request = Request::send(&mut steam, 1, Kind::Unsubscribe, 500).expect("sent");
    assert_eq!(
        request.poll(&mut steam, 500 + ANSWER_WAIT_MS - 1),
        Polled::Pending
    );
    assert_eq!(
        request.poll(&mut steam, 500 + ANSWER_WAIT_MS),
        Polled::Failed("no answer about item 1 in 30 s".to_owned())
    );
}

#[test]
fn a_request_steam_refuses_says_so_at_once() {
    let mut steam = Fake::with_items(1);
    steam.refuse_requests = true;
    for kind in [Kind::GetVote, Kind::SetVote { up: true }, Kind::Unsubscribe] {
        assert_eq!(
            Request::send(&mut steam, 1, kind, 0),
            Err("Steam refused the request about item 1".to_owned()),
            "{kind:?}"
        );
    }
}
