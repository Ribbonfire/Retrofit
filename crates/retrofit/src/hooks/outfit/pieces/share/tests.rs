use super::*;
use crate::hooks::outfit::pieces::wire::codec::tests::{as_sent, wearing_items};

const ME: u64 = 1;
const FRIEND: u64 = 2;
const STRANGER: u64 = 3;

#[derive(Default)]
struct Fake {
    accepted: Vec<u64>,
    closed: Vec<u64>,
    sent: Vec<Received>,
    waiting: Vec<Received>,
}

impl Post for Fake {
    fn accept(&mut self, player: u64) {
        self.accepted.push(player);
    }

    fn close(&mut self, player: u64) {
        self.closed.push(player);
    }

    fn send(&mut self, player: u64, message: &[u8]) -> bool {
        self.sent.push((player, message.to_vec()));
        true
    }

    fn receive(&mut self) -> Vec<Received> {
        let count = self.waiting.len().min(16);
        self.waiting.drain(..count).collect()
    }
}

fn eight() -> Look {
    wearing_items(&[1, 2, 3, 4, 5, 6, 7, 8])
}

#[test]
fn one_who_wears_eight_skins_is_seen_in_all_of_them_by_one_who_asks() {
    let (mut wearer, mut viewer) = (Share::new(), Share::new());
    let (mut wearers_post, mut viewers_post) = (Fake::default(), Fake::default());
    let now = Instant::now();
    let seen = BTreeMap::from([(ME, as_sent(&eight()))]);
    let viewers = BTreeMap::from([(FRIEND, [None; SLOTS])]);
    viewer.look(&seen, None, true, &mut viewers_post, now);
    assert_eq!(viewers_post.sent, [(ME, ASK.to_vec())]);

    wearers_post.waiting = vec![(FRIEND, ASK.to_vec())];
    wearer.look(&viewers, Some(&eight()), true, &mut wearers_post, now);
    assert_eq!(wearers_post.accepted, [FRIEND]);
    let [(FRIEND, told)] = &wearers_post.sent[..] else {
        panic!("one answer: {:?}", wearers_post.sent);
    };

    viewers_post.waiting = vec![(ME, told.clone())];
    viewer.look(&seen, None, true, &mut viewers_post, now + LOOK_EVERY);
    assert_eq!(viewer.looks.get(&ME), Some(&eight()));
    viewer.look(&seen, None, true, &mut viewers_post, now + ASK_AGAIN * 2);
    assert_eq!(viewers_post.sent.len(), 1, "known, so not asked again");
    assert_eq!(viewers_post.closed, [ME], "nothing more to hear");
    viewer.look(&BTreeMap::new(), None, true, &mut viewers_post, now);
    assert!(viewer.looks.is_empty(), "gone from the world");
}

#[test]
fn steam_is_left_alone_while_nobody_wears_more_than_five() {
    let five = wearing_items(&[1, 2, 3, 4, 5]);
    let mut post = Fake {
        waiting: vec![(FRIEND, ASK.to_vec())],
        ..Fake::default()
    };
    let others = BTreeMap::from([(FRIEND, five)]);
    Share::new().look(&others, Some(&five), true, &mut post, Instant::now());
    Share::new().look(
        &BTreeMap::new(),
        Some(&eight()),
        true,
        &mut post,
        Instant::now(),
    );
    assert!(post.accepted.is_empty() && post.sent.is_empty());
    assert_eq!(post.waiting.len(), 1);
}

#[test]
fn a_question_is_repeated_soon_twelve_times_then_rarely_and_afresh_for_a_new_look() {
    let mut share = Share::new();
    let mut post = Fake::default();
    let mut now = Instant::now();
    let seen = BTreeMap::from([(FRIEND, as_sent(&eight()))]);
    share.look(&seen, None, true, &mut post, now);
    share.look(&seen, None, true, &mut post, now + ASK_AGAIN / 2);
    assert_eq!(post.sent.len(), 1);
    for _ in 0..22 {
        now += ASK_AGAIN;
        share.look(&seen, None, true, &mut post, now);
    }
    assert_eq!(post.sent.len(), 12);
    now += ASK_AGAIN;
    share.look(&seen, None, true, &mut post, now);
    assert_eq!(post.sent.len(), 13, "a minute after the twelfth");
    let other = as_sent(&wearing_items(&[1, 2, 3, 4, 9, 6]));
    share.look(
        &BTreeMap::from([(FRIEND, other)]),
        None,
        true,
        &mut post,
        now,
    );
    assert_eq!(post.sent.len(), 14);
}

#[test]
fn a_player_is_answered_once_in_two_seconds_and_a_stranger_never() {
    let mut share = Share::new();
    let mut post = Fake::default();
    let now = Instant::now();
    let others = BTreeMap::from([(FRIEND, [None; SLOTS])]);
    let ask = |from| (from, ASK.to_vec());
    for (after, answers) in [(0, 1), (1, 1), (2, 2)] {
        post.waiting = vec![ask(STRANGER), ask(FRIEND), ask(FRIEND)];
        let now = now + Duration::from_secs(after);
        share.look(&others, Some(&eight()), true, &mut post, now);
        assert_eq!(post.sent.len(), answers, "after {after} s");
    }
    assert!(post.sent.iter().all(|(to, _)| *to == FRIEND));
}

#[test]
fn an_answer_that_is_not_the_senders_look_is_not_taken() {
    let now = Instant::now();
    let seen = BTreeMap::from([(FRIEND, as_sent(&eight()))]);
    let other = wearing_items(&[1, 2, 3, 4, 9, 6, 7, 8]);
    let mut partly = eight();
    partly[7] = None;
    let mut long = answer(&eight());
    long.push(0);
    let wrong = [
        (STRANGER, answer(&eight())),
        (FRIEND, answer(&other)),
        (FRIEND, answer(&partly)),
        (FRIEND, long),
        (FRIEND, answer(&eight())[..20].to_vec()),
        (FRIEND, Vec::new()),
    ];
    for message in wrong {
        let mut share = Share::new();
        let mut post = Fake {
            waiting: vec![message.clone()],
            ..Fake::default()
        };
        share.look(&seen, None, true, &mut post, now);
        assert!(share.looks.is_empty(), "{message:?}");
    }
}

#[test]
fn an_answer_carries_every_kind_of_piece_and_no_outfit_piece_it_does_not_have() {
    let mut look = wearing_items(&[1, 1 << 40, 3]);
    look[7] = Some(Named::Piece(Tag::Outfit(5)));
    let mut message = answer(&look);
    assert_eq!(message.len(), ANSWER_BYTES);
    assert_eq!(parse(&message), Some(look));
    message[ANSWER.len() + 7 * SLOT_BYTES + 8] = 6;
    assert_eq!(parse(&message), None);
    for (slot, place) in [(0, 0), (1, 16)] {
        let mut look = [None; SLOTS];
        look[slot] = Some(Named::Piece(Tag::Skin { item: 5, place }));
        assert_eq!(parse(&answer(&look)), None, "slot {slot}, place {place}");
    }
}

#[test]
fn a_flood_holds_up_no_other_player() {
    let others = BTreeMap::from([(FRIEND, [None; SLOTS]), (STRANGER, [None; SLOTS])]);
    let mut post = Fake {
        waiting: vec![(STRANGER, b"flood".to_vec()); 900],
        ..Fake::default()
    };
    post.waiting.push((FRIEND, ASK.to_vec()));
    let mut share = Share::new();
    let now = Instant::now();
    share.look(&others, Some(&eight()), true, &mut post, now);
    assert_eq!(post.sent, [(FRIEND, answer(&eight()))]);
    share.look(&others, None, true, &mut post, now);
    assert_eq!(post.closed, [FRIEND, STRANGER]);
}

#[test]
fn a_player_who_left_is_heard_no_more() {
    let mut post = Fake::default();
    let mut share = Share::new();
    let now = Instant::now();
    let both = BTreeMap::from([(FRIEND, [None; SLOTS]), (STRANGER, [None; SLOTS])]);
    share.look(&both, Some(&eight()), true, &mut post, now);
    let one = BTreeMap::from([(FRIEND, [None; SLOTS])]);
    share.look(&one, Some(&eight()), true, &mut post, now);
    assert_eq!(post.closed, [STRANGER]);
}

#[test]
fn with_the_skins_plain_others_are_answered_and_nobody_is_asked() {
    let others = BTreeMap::from([(FRIEND, as_sent(&eight()))]);
    let mut post = Fake {
        waiting: vec![(FRIEND, ASK.to_vec())],
        ..Fake::default()
    };
    let now = Instant::now();
    Share::new().look(&others, None, false, &mut post, now);
    assert!(post.sent.is_empty());
    Share::new().look(&others, Some(&eight()), false, &mut post, now);
    assert_eq!(post.sent, [(FRIEND, answer(&eight()))]);
}

#[test]
fn the_log_gets_only_so_many_lines() {
    let mut share = Share::new();
    let mut lines = 0;
    for item in 10..500 {
        let look = as_sent(&wearing_items(&[1, 2, 3, 4, item, 1000]));
        let others = BTreeMap::from([(FRIEND, look)]);
        let mut post = Fake::default();
        lines += (share.look(&others, None, true, &mut post, Instant::now())).len();
        assert_eq!(post.sent.len(), 1);
    }
    assert_eq!(lines, MOST_LINES);
}
