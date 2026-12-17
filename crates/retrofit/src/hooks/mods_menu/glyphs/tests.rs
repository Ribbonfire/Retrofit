use super::*;

const ASCII: (u32, u32) = (0x21, 0x7e);
const CYRILLIC: (u32, u32) = (0x400, 0x4ff);

/// Fonts as in the English game: the requested one is Latin only, and others cover Cyrillic at various sizes, not
/// always nearest first.
fn glyphs() -> Glyphs {
    let font = |name: &CStr, size, coverage| Font {
        name: name.to_owned(),
        size,
        coverage,
    };
    Glyphs {
        fonts: vec![
            font(c"Intl", 18.0, 1),
            font(c"Name", 7.0, 0),
            font(c"Larger", 9.0, 1),
            font(c"Smaller", 5.0, 1),
            font(c"Digits", 3.0, 3),
            font(c"SmallCaps", 7.0, 2),
        ],
        coverages: vec![
            Coverage::from_codes(vec![ASCII]),
            Coverage::from_codes(vec![ASCII, CYRILLIC]),
            Coverage::from_codes(vec![ASCII, ('ɪ' as u32, 'ɪ' as u32)]),
            Coverage::from_codes(vec![(0x30, 0x39)]),
        ],
    }
}

fn fitted(text: &str, wanted: &CStr) -> (Option<String>, Option<CString>) {
    let Fitted { text, font } = glyphs().fit(text, wanted);
    (text, font)
}

#[test]
fn a_text_its_font_draws_is_written_as_it_is() {
    for text in ["", "tnt1000", "two\nlines\tof it"] {
        assert_eq!(fitted(text, c"Name"), (None, None), "{text:?}");
    }
    assert_eq!(fitted("Лісовик", c"Intl"), (None, None));
}

#[test]
fn a_text_in_letters_its_font_lacks_goes_to_the_nearest_font_with_them_the_smaller_of_two_as_near()
{
    assert_eq!(
        fitted("іще один сокіл", c"Name"),
        (
            Some("іще один сокіл".to_owned()),
            Some(c"Smaller".to_owned())
        )
    );
}

#[test]
fn a_font_much_larger_than_the_one_asked_for_never_stands_in() {
    assert_eq!(
        fitted("12 ж", c"Digits"),
        (Some("12 ?".to_owned()), None),
        "every font with the letter is more than half again as large"
    );
}

#[test]
fn letters_dressed_up_as_symbols_are_written_plain_in_the_font_asked_for_and_the_symbols_left_out()
{
    assert_eq!(
        fitted("by ✞♛ɢʀᴜᴍᴘ ᴋɴɪᴛ", c"Name"),
        (Some("by GRUMP KNIT".to_owned()), None)
    );
    assert_eq!(
        fitted("wait… “𝐍𝐎”", c"Name"),
        (Some("wait... \"NO\"".to_owned()), None)
    );
}

#[test]
fn a_name_in_small_capitals_is_folded_whole_or_not_at_all() {
    assert_eq!(
        fitted("ᴋɪ", c"SmallCaps"),
        (Some("KI".to_owned()), None),
        "the font draws one of the two"
    );
    assert_eq!(fitted("ɪ", c"SmallCaps"), (None, None));
}

#[test]
fn the_gaps_lost_characters_leave_are_closed_and_lines_kept() {
    assert_eq!(
        fitted("✞ a ✞ b ✞\n✞ c ✞", c"Name"),
        (Some("a b\nc".to_owned()), None)
    );
}

#[test]
fn a_text_no_font_draws_any_of_is_a_question_mark_in_the_font_asked_for() {
    assert_eq!(fitted("星河", c"Name"), (Some("?".to_owned()), None));
    assert_eq!(
        fitted("星河 ж", c"Name"),
        (Some("? ж".to_owned()), Some(c"Smaller".to_owned())),
        "the font that draws the most of it"
    );
}

#[test]
fn a_font_that_is_none_of_the_games_whole_ones_is_written_in_as_asked() {
    assert_eq!(fitted("星河", c"SM_Digital"), (None, None));
}

#[test]
#[ignore = "needs the game: RETROFIT_GAME_DIR=<the folder holding Data>"]
fn the_games_fonts_in_every_language_draw_real_workshop_titles() {
    let game =
        std::path::PathBuf::from(std::env::var("RETROFIT_GAME_DIR").expect("RETROFIT_GAME_DIR"));
    let load = |language: &str| source::load(&game, language).expect("the language's fonts");
    let english = load("English");
    let fit = |text: &str, font: &CStr| english.fit(text, font);
    assert_eq!(
        fit("іще один сокіл Зілінки.tile", c"SM_ButtonTiny"),
        Fitted {
            text: Some("іще один сокіл Зілінки.tile".to_owned()),
            font: Some(c"SM_TextTiny".to_owned())
        }
    );
    assert_eq!(
        fit("пижонщина", c"SM_Header").font,
        Some(c"SM_TextSmall".to_owned())
    );
    assert_eq!(
        fit("by ✞♛ɢʀᴜᴍᴘ ᴋɴɪᴛ", c"SM_TextTiny"),
        Fitted {
            text: Some("by GRUMP KNIT".to_owned()),
            font: None
        }
    );
    assert_eq!(
        fit("by 星河", c"SM_TextTiny"),
        Fitted {
            text: Some("by ?".to_owned()),
            font: None
        }
    );
    assert_eq!(
        load("Chinese").fit("by 星河", c"SM_TextTiny"),
        Fitted::default()
    );
    for language in ["Chinese", "Japanese", "Korean"] {
        assert_eq!(
            load(language).fit("Лісовик", c"SM_TextTiny"),
            Fitted {
                text: Some("Лiсовик".to_owned()),
                font: None
            },
            "{language}'s fonts draw Russian's letters only"
        );
    }
    for language in [
        "Brazilian",
        "French",
        "German",
        "Italian",
        "Polish",
        "Russian",
        "Spanish",
    ] {
        assert_eq!(
            load(language).fit("Лісовик", c"SM_TextTiny"),
            Fitted::default(),
            "{language}"
        );
    }
}
