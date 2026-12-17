use super::*;

#[derive(Default)]
struct FakePost {
    accepted: Vec<u64>,
    sent: Vec<(u64, Vec<u8>)>,
    inbox: Vec<Received>,
    refused: BTreeSet<u64>,
}

impl Post for FakePost {
    fn accept(&mut self, player: u64) {
        self.accepted.push(player);
    }

    fn send(&mut self, player: u64, message: &[u8]) -> bool {
        self.sent.push((player, message.to_vec()));
        !self.refused.contains(&player)
    }

    fn receive(&mut self) -> Vec<Received> {
        std::mem::take(&mut self.inbox)
    }
}

fn players(ids: &[u64]) -> BTreeSet<u64> {
    ids.iter().copied().collect()
}

#[test]
fn a_host_tells_every_player_at_once_then_only_the_new_ones_until_it_is_time_again() {
    let (mut from_host, mut post, start) = (FromHost::new(), FakePost::default(), Instant::now());
    let (heard, line) = from_host.look(&players(&[7, 9]), Some(true), &mut post, start);
    assert_eq!(heard, None, "a host hears nothing");
    assert_eq!(
        post.sent,
        [(7, b"RFK1\x01".to_vec()), (9, b"RFK1\x01".to_vec())]
    );
    assert_eq!(
        line.as_deref(),
        Some("keep advanced: 2 joined player(s) told it is on")
    );

    post.sent.clear();
    let soon = start + Duration::from_secs(1);
    let (_, line) = from_host.look(&players(&[7, 9, 11]), Some(true), &mut post, soon);
    assert_eq!(
        post.sent,
        [(11, b"RFK1\x01".to_vec())],
        "only the one who joined"
    );
    assert_eq!(
        line.as_deref(),
        Some("keep advanced: 1 joined player(s) told it is on")
    );

    post.sent.clear();
    let later = start + TELL_EVERY;
    let (_, line) = from_host.look(&players(&[7, 9, 11]), Some(true), &mut post, later);
    assert_eq!(post.sent.len(), 3, "everyone again, for a dropped word");
    assert_eq!(line, None, "nothing new to say");
}

#[test]
fn a_player_who_left_and_came_back_is_told_at_once() {
    let (mut from_host, mut post, start) = (FromHost::new(), FakePost::default(), Instant::now());
    let _ = from_host.look(&players(&[7, 9]), Some(true), &mut post, start);
    let _ = from_host.look(
        &players(&[9]),
        Some(true),
        &mut post,
        start + Duration::from_secs(1),
    );
    post.sent.clear();
    let (_, line) = from_host.look(
        &players(&[7, 9]),
        Some(true),
        &mut post,
        start + Duration::from_secs(2),
    );
    assert_eq!(post.sent, [(7, b"RFK1\x01".to_vec())]);
    assert_eq!(
        line.as_deref(),
        Some("keep advanced: 1 joined player(s) told it is on")
    );
}

#[test]
fn a_change_is_told_to_everyone_at_once() {
    let (mut from_host, mut post, start) = (FromHost::new(), FakePost::default(), Instant::now());
    let _ = from_host.look(&players(&[7]), Some(true), &mut post, start);
    post.sent.clear();
    let (_, line) = from_host.look(
        &players(&[7]),
        Some(false),
        &mut post,
        start + Duration::from_secs(1),
    );
    assert_eq!(post.sent, [(7, b"RFK1\x00".to_vec())]);
    assert_eq!(
        line.as_deref(),
        Some("keep advanced: 1 joined player(s) told it is off")
    );
}

#[test]
fn a_player_steam_refused_is_told_again_at_the_next_look() {
    let (mut from_host, mut post, start) = (FromHost::new(), FakePost::default(), Instant::now());
    post.refused.insert(7);
    let (_, line) = from_host.look(&players(&[7]), Some(true), &mut post, start);
    assert_eq!(line, None, "nobody was told");
    post.refused.clear();
    post.sent.clear();
    let _ = from_host.look(
        &players(&[7]),
        Some(true),
        &mut post,
        start + Duration::from_secs(1),
    );
    assert_eq!(post.sent, [(7, b"RFK1\x01".to_vec())]);
}

#[test]
fn a_client_accepts_the_players_and_takes_the_word_of_one_of_its_world() {
    let (mut from_host, mut post, start) = (FromHost::new(), FakePost::default(), Instant::now());
    post.inbox = vec![(5, b"RFK1\x00".to_vec()), (7, b"RFK1\x01".to_vec())];
    let (heard, line) = from_host.look(&players(&[7, 9]), None, &mut post, start);
    assert_eq!(post.accepted, [7, 9]);
    assert_eq!(heard, Some(true), "player 5 is not of this world");
    assert_eq!(line.as_deref(), Some("keep advanced: the host has it on"));
    let (heard, line) = from_host.look(
        &players(&[7, 9]),
        None,
        &mut post,
        start + Duration::from_secs(1),
    );
    assert_eq!(
        (heard, line),
        (Some(true), None),
        "kept between words, said once"
    );
}

#[test]
fn a_client_forgets_the_word_after_silence_or_with_nobody_else_in_the_world() {
    let (mut from_host, mut post, start) = (FromHost::new(), FakePost::default(), Instant::now());
    post.inbox = vec![(7, b"RFK1\x01".to_vec())];
    let _ = from_host.look(&players(&[7]), None, &mut post, start);
    let (heard, line) = from_host.look(&players(&[7]), None, &mut post, start + SILENT);
    assert_eq!(heard, None);
    assert_eq!(
        line.as_deref(),
        Some("keep advanced: no word from the host")
    );

    post.inbox = vec![(7, b"RFK1\x00".to_vec())];
    let _ = from_host.look(&players(&[7]), None, &mut post, start + SILENT);
    let (heard, _) = from_host.look(&players(&[]), None, &mut post, start + SILENT);
    assert_eq!(heard, None, "the host left");
}

#[test]
fn a_client_forgets_the_word_once_its_sender_is_gone_though_others_stay() {
    let (mut from_host, mut post, start) = (FromHost::new(), FakePost::default(), Instant::now());
    post.inbox = vec![(7, b"RFK1\x01".to_vec())];
    let (heard, _) = from_host.look(&players(&[7, 9]), None, &mut post, start);
    assert_eq!(heard, Some(true));
    // Straight into another world whose host runs no Retrofit; player 7 is not in it.
    let (heard, line) = from_host.look(&players(&[9, 11]), None, &mut post, start + LOOK_EVERY);
    assert_eq!(heard, None);
    assert_eq!(
        line.as_deref(),
        Some("keep advanced: no word from the host")
    );
}

#[test]
fn only_the_exact_message_is_a_word() {
    assert_eq!(parse(b"RFK1\x01"), Some(true));
    assert_eq!(parse(b"RFK1\x00"), Some(false));
    for wrong in [&b"RFK1\x02"[..], b"RFK1", b"RFK1\x01\x00", b"RFL1\x01", b""] {
        assert_eq!(parse(wrong), None, "{wrong:?}");
    }
}
