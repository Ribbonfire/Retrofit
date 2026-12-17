use retrofit_testfolder::TestFolder;

use super::*;
use crate::hooks::option_rows::Row;
use crate::hooks::option_rows::on_off::Feature;
use crate::hooks::outfit::skins_row::SkinsRow;
use crate::hooks::part_switches;

#[test]
fn the_log_line_says_how_many_went_in_and_what_is_missing() {
    assert_eq!(
        added_line(6, &[]),
        "outfit pieces: 6 of 6 outfit pieces in the character menu"
    );
    assert_eq!(
        added_line(6, &["Santa hat", "Cap"]),
        "outfit pieces: 4 of 6 outfit pieces in the character menu; not in: Santa hat, Cap"
    );
}

#[test]
fn each_folder_the_game_took_or_turned_down_is_said_by_its_variable() {
    let content = Content {
        key: "1".to_owned(),
        folder: "D:/x".to_owned(),
    };
    assert_eq!(
        registered_line(&content, true),
        "outfit pieces: the game knows $CONTENT_1"
    );
    assert_eq!(
        registered_line(&content, false),
        "outfit pieces: the game turned $CONTENT_1 down; its pieces stay out"
    );
}

#[test]
fn the_start_sets_the_skins_switch_quietly_and_a_move_in_game_dresses_the_players_again() {
    // The switch is process-wide; only this test moves it.
    let _ = redress::take_request();
    let _ = take_menu_request();
    init_skins(false);
    assert_eq!(switch::skins(), switch::Skins::Plain);
    assert!(
        !redress::take_request(),
        "the start's choice dresses nobody again"
    );
    init_skins(true);
    assert!(!redress::take_request());
    assert!(!take_menu_request(), "nor the main menu's character");
    assert!(!redress::watching(), "nor does it watch the ticks");
    show_skins(false);
    assert!(redress::watching());
    assert_eq!(switch::skins(), switch::Skins::Plain);
    assert!(
        redress::take_request(),
        "a moved switch dresses the players again"
    );
    assert!(take_menu_request(), "and the main menu's character");
    assert!(!take_menu_request(), "once");
    show_skins(false);
    assert!(
        !redress::take_request(),
        "a switch left as it was asks for nothing"
    );
    assert!(!take_menu_request());
    let folder = TestFolder::new("skins-switch");
    let ini = folder.join("retrofit.ini");
    std::fs::write(&ini, "community_skins=1").expect("written");
    let line = part_switches::store_skins(Row::Skins, &ini);
    let stored = std::fs::read_to_string(&ini).expect("read");
    assert_eq!(
        line,
        "community skins: off from the Display page, saved in retrofit.ini"
    );
    assert_eq!(stored.trim_end(), "community_skins=0", "saved as it is now");
    let row = SkinsRow::SWITCH;
    assert!(!(row.is_on)(), "the options' row shows the same switch");
    assert!((row.set)(true), "and moves it");
    assert!((row.is_on)());
    assert_eq!(switch::skins(), switch::Skins::Shown);
    assert!(redress::take_request());
    assert!(take_menu_request());
}
