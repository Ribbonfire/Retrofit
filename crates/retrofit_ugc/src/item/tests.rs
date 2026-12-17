use super::*;

fn details(id: u64, title: &[u8]) -> Details<'_> {
    Details {
        id,
        result: RESULT_OK,
        title,
        description: b"A long description\0garbage after the end",
        owner: 76_561_198_000_000_001,
        updated: 1_700_000_500,
        subscribed: 1_764_000_000,
        file_size: 1234,
        votes_up: 10,
        votes_down: 2,
        score: 0.75,
    }
}

#[test]
fn an_item_is_read_with_every_field() {
    let item = Item::read(
        &details(42, b"Retro hat\0\0\0"),
        b"https://images.steamusercontent.com/ugc/1/\0",
        Some(900),
    )
    .expect("an OK result");
    assert_eq!(
        item,
        Item {
            id: 42,
            title: "Retro hat".to_owned(),
            description: "A long description".to_owned(),
            owner: 76_561_198_000_000_001,
            updated: 1_700_000_500,
            subscribed: 1_764_000_000,
            file_size: 1234,
            votes_up: 10,
            votes_down: 2,
            score: 0.75,
            preview_url: Some("https://images.steamusercontent.com/ugc/1/".to_owned()),
            subscriptions: Some(900),
        }
    );
}

#[test]
fn a_result_that_is_not_ok_is_no_item() {
    let mut failed = details(42, b"x\0");
    failed.result = 2;
    assert_eq!(Item::read(&failed, b"\0", None), None);
}

#[test]
fn empty_texts_and_a_negative_size_read_safely() {
    let mut odd = details(7, b"\0");
    odd.file_size = -1;
    let item = Item::read(&odd, b"\0", None).expect("an OK result");
    assert_eq!(item.title, "");
    assert_eq!(item.file_size, 0);
    assert_eq!(item.preview_url, None);
}

#[test]
fn c_text_ends_at_the_first_nul_or_the_array_and_replaces_broken_utf8() {
    assert_eq!(c_text(b"abc\0def"), "abc");
    assert_eq!(c_text(b"abc"), "abc");
    assert_eq!(c_text(b""), "");
    assert_eq!(c_text("Шапка\0".as_bytes()), "Шапка");
    assert_eq!(c_text(b"a\xffb\0"), "a\u{fffd}b");
}
