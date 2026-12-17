use std::path::Path;

use super::fetch::tests::{Fake, SKIN, WANTED, worn};
use super::*;
use crate::game::build::character;
use crate::hooks::outfit::pieces::outfit;
use crate::hooks::outfit::pieces::skin_files::tests::{Folder, example};
use crate::hooks::outfit::pieces::slots::{set_colour, set_mark};
use crate::hooks::outfit::pieces::table::tests::with_skin;
use crate::hooks::outfit::pieces::wire::codec::tests::hold_items;

fn look(halves: &[(usize, u16)]) -> Character {
    let mut look = [0; character::SIZE];
    for &(slot, half) in halves {
        set_mark(&mut look, slot, half);
    }
    look
}

fn others(folder: &Folder, item: PathBuf) -> Others {
    Others {
        folder: folder.0.to_path_buf(),
        item_folder: Box::new(move |_| Some(item.clone())),
        allowed: Box::new(|_, _| Ok(())),
    }
}

fn example_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../retrofit_skins/fixtures/skin")
}

fn made(item: u64) -> Made {
    let folder = Folder::new(&format!("seen-{item}"));
    skin_files::make(&example(item), &folder.0, true).expect("made")
}

#[test]
fn the_items_a_look_names_and_the_table_lacks_are_missing() {
    let table = with_skin();
    let mut look = look(&[]);
    hold_items(&mut look, &[42, 77, 78, 77]);
    assert_eq!(missing(&table, &look), [77, 78], "42 is in the table");
}

#[test]
fn the_outfits_tags_name_its_item_until_it_is_here() {
    let worn = look(&[(7, 0x4000), (3, 0x4002)]);
    let empty = Table::default();
    assert_eq!(missing(&empty, &worn), [outfit::ITEM]);
    assert!(missing(&with_skin(), &worn).is_empty());
    let mut legacy = look(&[]);
    set_colour(&mut legacy, 7, 0x5653_4300);
    assert_eq!(missing(&empty, &legacy), [outfit::ITEM], "0.5.8's word");
    set_colour(&mut legacy, 7, 0x5653_4306);
    assert!(missing(&empty, &legacy).is_empty());
    let unknown = look(&[(7, 0x4006)]);
    assert!(missing(&empty, &unknown).is_empty(), "no piece of it");
}

#[test]
fn another_player_is_an_account_that_is_not_this_one() {
    let id = |account: u64| INDIVIDUAL << 32 | account;
    assert!(is_another(id(7), 8));
    assert!(!is_another(id(8), 8));
    assert!(!is_another(0, 8));
    assert!(!is_another(7, 8), "no player's id");
}

#[test]
fn a_look_comes_once_a_second() {
    let mut seen = Seen::new();
    let now = Instant::now();
    assert!(seen.due(now));
    assert!(!seen.due(now + LOOK_EVERY / 2));
    assert!(seen.due(now + LOOK_EVERY));
    assert!(!seen.due(now + LOOK_EVERY));
}

fn worn_by(player: u64, items: &[u64]) -> Vec<Wanted> {
    items.iter().map(|&item| worn(player, item)).collect()
}

fn no_skin() -> Result<Made, Failure> {
    Err(Failure::ForGood("it is no skin".to_owned()))
}

#[test]
fn one_item_is_fetched_at_a_time_and_none_twice() {
    let mut seen = Seen::new();
    let now = Instant::now();
    let wanted = worn_by(7, &[1, 2]);
    assert_eq!(seen.next(&wanted, now), Some(worn(7, 1)));
    assert_eq!(seen.next(&wanted, now), None, "at work");
    let line = seen.finish(worn(7, 1), Ok(made(1)), now);
    assert_eq!(
        line,
        "seen skins: item 1 is here for another player, 1 piece(s)"
    );
    assert_eq!(seen.ready.len(), 1);
    assert_eq!(seen.next(&wanted, now), Some(worn(7, 2)));
    let line = seen.finish(worn(7, 2), no_skin(), now);
    assert_eq!(line, "seen skins: item 2 left out, it is no skin");
    assert_eq!(seen.next(&wanted, now + TRY_AGAIN * 10), None);
}

#[test]
fn one_steam_failed_on_is_tried_again_a_minute_later_three_times_in_all() {
    let mut seen = Seen::new();
    let mut now = Instant::now();
    let wanted = worn_by(7, &[1]);
    let failed = || Err(Failure::ForNow("no answer".to_owned()));
    for _ in 1..MOST_TRIES {
        assert_eq!(seen.next(&wanted, now), Some(worn(7, 1)));
        assert_eq!(
            seen.finish(worn(7, 1), failed(), now),
            "seen skins: item 1 did not come, no answer; it is tried again"
        );
        assert_eq!(seen.next(&wanted, now), None);
        now += TRY_AGAIN;
    }
    assert_eq!(seen.next(&wanted, now), Some(worn(7, 1)));
    assert_eq!(
        seen.finish(worn(7, 1), failed(), now),
        "seen skins: item 1 left out, no answer"
    );
    assert_eq!(seen.next(&wanted, now + TRY_AGAIN), None);
    assert_eq!(seen.looked_up_for(7), 1, "its tries are one item");
}

#[test]
fn a_world_left_in_the_middle_costs_the_item_no_try() {
    let mut seen = Seen::new();
    let now = Instant::now();
    let wanted = worn_by(7, &[1]);
    for _ in 0..=MOST_TRIES {
        assert_eq!(seen.next(&wanted, now), Some(worn(7, 1)));
        assert_eq!(
            seen.finish(worn(7, 1), Err(Failure::Stopped), now),
            "seen skins: item 1 waits until skins are looked for again"
        );
    }
    assert_eq!(seen.looked_up_for(7), 1);
    assert_eq!(seen.next(&wanted, now), Some(worn(7, 1)));
    assert_eq!(
        seen.finish(
            worn(7, 1),
            Err(Failure::ForNow("no answer".to_owned())),
            now
        ),
        "seen skins: item 1 did not come, no answer; it is tried again"
    );
}

#[test]
fn the_player_who_has_had_the_fewest_comes_first_and_none_has_more_than_his_share() {
    let mut seen = Seen::new();
    let now = Instant::now();
    let many: Vec<u64> = (100..200).collect();
    let mut wanted = worn_by(1, &many);
    for item in &many[..PLAYER_ITEMS - 1] {
        assert_eq!(seen.next(&wanted, now), Some(worn(1, *item)));
        seen.finish(worn(1, *item), no_skin(), now);
    }
    wanted.extend(worn_by(2, &[7, 8]));
    for item in [worn(2, 7), worn(2, 8), worn(1, many[PLAYER_ITEMS - 1])] {
        assert_eq!(seen.next(&wanted, now), Some(item));
        seen.finish(item, no_skin(), now);
    }
    assert_eq!(seen.next(&wanted, now), None, "the first has had his share");
    assert_eq!(seen.looked_up_for(1), PLAYER_ITEMS);
}

#[test]
fn an_item_past_one_players_share_still_comes_for_another() {
    let mut seen = Seen::new();
    let now = Instant::now();
    let past = Err(Failure::PastShare("128 MB came".to_owned()));
    assert_eq!(seen.next(&worn_by(1, &[5]), now), Some(worn(1, 5)));
    assert_eq!(
        seen.finish(worn(1, 5), past, now),
        "seen skins: item 5 left out for the player who wears it, 128 MB came"
    );
    assert_eq!(seen.next(&worn_by(1, &[5]), now + TRY_AGAIN), None);
    let both = [worn(1, 5), worn(2, 5)];
    assert_eq!(seen.next(&both, now), Some(worn(2, 5)));
}

#[test]
fn a_game_looks_up_so_many_items_for_all_players_together() {
    let mut seen = Seen::new();
    let now = Instant::now();
    let wanted: Vec<Wanted> = (0..100).flat_map(|at| worn_by(at, &[1000 + at])).collect();
    let mut looked_up = 0;
    while let Some(item) = seen.next(&wanted, now) {
        seen.finish(item, no_skin(), now);
        looked_up += 1;
    }
    assert_eq!(looked_up, MOST_LOOKED_UP);
}

#[test]
fn a_skin_steam_brought_is_made_as_a_seen_one() {
    let folder = Folder::new("seen-brought");
    let others = others(&folder, example_folder());
    let mut steam = Fake::new(&[4]);
    let made = bring(&others, &mut steam, WANTED, &mut Spent::new()).expect("brought");
    assert_eq!(steam.asked, [42]);
    assert!(
        made.pieces
            .iter()
            .all(|piece| piece.seen && piece.item == 42)
    );
    assert!(folder.0.join("skin_rends/42_0_f.rend").is_file());
}

#[test]
fn an_item_that_is_no_skin_or_is_in_quarantine_is_left_out_for_good() {
    let folder = Folder::new("seen-refused");
    let no_skin = others(&folder, folder.0.to_path_buf());
    assert_eq!(
        bring(&no_skin, &mut Fake::new(&[4]), WANTED, &mut Spent::new()),
        Err(Failure::ForGood("it is no skin".to_owned()))
    );
    let listed = Others {
        allowed: Box::new(|item, _| Err(format!("{item} is on the list"))),
        ..others(&folder, example_folder())
    };
    let mut steam = Fake::new(&[4]);
    assert_eq!(
        bring(&listed, &mut steam, WANTED, &mut Spent::new()),
        Err(Failure::ForGood("42 is on the list".to_owned()))
    );
    assert!(steam.asked.is_empty(), "a listed one is not downloaded");
    assert!(!folder.0.join("skin_rends").exists(), "nothing written");
}

#[test]
fn outside_a_steam_library_steam_is_not_asked() {
    let folder = Folder::new("seen-nowhere");
    let others = Others {
        item_folder: Box::new(|_| None),
        ..others(&folder, PathBuf::new())
    };
    let mut steam = Fake {
        facts: Ok(SKIN),
        ..Fake::new(&[4])
    };
    assert!(bring(&others, &mut steam, WANTED, &mut Spent::new()).is_err());
    assert!(steam.asked.is_empty());
}

#[test]
fn with_no_tick_that_looks_for_skins_the_worker_is_to_stop() {
    assert!(!looking(), "no test ticks");
}
