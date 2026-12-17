//! The text that shows the physics speed-up's state (`speed_up::state`) in the game.
//!
//! The main menu line reads "Physics speed-up: works", or "works in part (no AVX2/FMA3)" in the readout's warning
//! yellow, and is absent while the player has the speed-up off. The Detailed readout gives it a line of its own: On,
//! Partial with the same reason in yellow, or Off in yellow. The text is translated into the game's language
//! (`crate::language`), with English for any language not listed; On and Off are the game's own tags, which MyGUI
//! translates itself. No string may contain `#`, which MyGUI reads as a colour code or a tag.

use crate::hooks::readout::status::Status;
use crate::language;
use crate::speed_up::state::{Reason, State};

/// The game's tags for "On" and "Off", as its own option rows use them.
const ON: &str = "#{ON}";
const OFF: &str = "#{OFF}";
/// The reason shown in verify mode: the setting as written in retrofit.ini, untranslated.
const VERIFY: &str = "mode=verify";

/// The text in one language.
#[derive(Debug)]
pub struct Words {
    /// "Physics speed-up". The Gameplay page's row (`speed_up_row`) has labels of its own, which its tests keep equal
    /// to this followed by "(Retrofit)".
    label: &'static str,
    works: &'static str,
    works_in_part: &'static str,
    /// The readout's shorter form of "works in part".
    partial: &'static str,
    /// The reasons for a partial state (`Reason`), other than verify mode, which has `VERIFY`.
    no_cpu: &'static str,
    game_version: &'static str,
    other_mod: &'static str,
    after_error: &'static str,
}

const ENGLISH: Words = Words {
    label: "Physics speed-up",
    works: "works",
    works_in_part: "works in part",
    partial: "Partial",
    no_cpu: "no AVX2/FMA3",
    game_version: "game version",
    other_mod: "another mod",
    after_error: "after an error",
};

/// The game's language folders with their text.
static WORDS: [(&str, Words); 11] = [
    (
        "Brazilian",
        Words {
            label: "Aceleração da física",
            works: "funciona",
            works_in_part: "funciona em parte",
            partial: "Parcial",
            no_cpu: "sem AVX2/FMA3",
            game_version: "versão do jogo",
            other_mod: "outro mod",
            after_error: "após um erro",
        },
    ),
    (
        "Chinese",
        Words {
            label: "物理加速",
            works: "正常运行",
            works_in_part: "部分运行",
            partial: "部分",
            no_cpu: "不支持 AVX2/FMA3",
            game_version: "游戏版本",
            other_mod: "其他模组",
            after_error: "出错后",
        },
    ),
    ("English", ENGLISH),
    (
        "French",
        Words {
            label: "Accélération de la physique",
            works: "fonctionne",
            works_in_part: "fonctionne en partie",
            partial: "Partiel",
            no_cpu: "sans AVX2/FMA3",
            game_version: "version du jeu",
            other_mod: "autre mod",
            after_error: "après une erreur",
        },
    ),
    (
        "German",
        Words {
            label: "Physikbeschleunigung",
            works: "aktiv",
            works_in_part: "teilweise aktiv",
            partial: "Teilweise",
            no_cpu: "kein AVX2/FMA3",
            game_version: "Spielversion",
            other_mod: "anderer Mod",
            after_error: "nach einem Fehler",
        },
    ),
    (
        "Italian",
        Words {
            label: "Accelerazione della fisica",
            works: "funziona",
            works_in_part: "funziona in parte",
            partial: "Parziale",
            no_cpu: "senza AVX2/FMA3",
            game_version: "versione del gioco",
            other_mod: "altra mod",
            after_error: "dopo un errore",
        },
    ),
    (
        "Japanese",
        Words {
            label: "物理演算の高速化",
            works: "動作中",
            works_in_part: "一部動作中",
            partial: "一部",
            no_cpu: "AVX2/FMA3 非対応",
            game_version: "ゲームのバージョン",
            other_mod: "他のMOD",
            after_error: "エラー後",
        },
    ),
    (
        "Korean",
        Words {
            label: "물리 가속",
            works: "작동 중",
            works_in_part: "일부 작동",
            partial: "일부",
            no_cpu: "AVX2/FMA3 미지원",
            game_version: "게임 버전",
            other_mod: "다른 모드",
            after_error: "오류 후",
        },
    ),
    (
        "Polish",
        Words {
            label: "Przyspieszenie fizyki",
            works: "działa",
            works_in_part: "działa częściowo",
            partial: "Częściowe",
            no_cpu: "brak AVX2/FMA3",
            game_version: "wersja gry",
            other_mod: "inny mod",
            after_error: "po błędzie",
        },
    ),
    (
        "Russian",
        Words {
            label: "Ускорение физики",
            works: "работает",
            works_in_part: "работает частично",
            partial: "Частично",
            no_cpu: "нет AVX2/FMA3",
            game_version: "версия игры",
            other_mod: "другой мод",
            after_error: "после ошибки",
        },
    ),
    (
        "Spanish",
        Words {
            label: "Aceleración de la física",
            works: "funciona",
            works_in_part: "funciona en parte",
            partial: "Parcial",
            no_cpu: "sin AVX2/FMA3",
            game_version: "versión del juego",
            other_mod: "otro mod",
            after_error: "tras un error",
        },
    ),
];

/// The text for `language`, a folder name as returned by `language::saved`.
pub(super) fn words(language: Option<&str>) -> &'static Words {
    language::pick(&WORDS, language).unwrap_or(&ENGLISH)
}

/// The label in `language`, which the Gameplay page's row starts with (checked by `speed_up_row`'s tests).
#[cfg(test)]
pub(super) fn label(language: Option<&str>) -> &'static str {
    words(language).label
}

/// The main menu line for `state`, or `None` while the speed-up is off.
pub(super) fn in_menu(state: State, words: &Words) -> Option<String> {
    match state {
        State::On => Some(format!("{}: {}", words.label, words.works)),
        State::Partial(reason) => Some(format!(
            "{}: {}{} ({})",
            words.label,
            warning(),
            words.works_in_part,
            reason_words(reason, words)
        )),
        State::Off => None,
    }
}

/// The Detailed readout's line for `state`.
pub(super) fn in_readout(state: State, words: &Words) -> String {
    match state {
        State::On => format!("{}: {ON}", words.label),
        State::Partial(reason) => format!(
            "{}: {}{} ({})",
            words.label,
            warning(),
            words.partial,
            reason_words(reason, words)
        ),
        State::Off => format!("{}: {}{OFF}", words.label, warning()),
    }
}

fn reason_words(reason: Reason, words: &Words) -> &'static str {
    match reason {
        Reason::Cpu => words.no_cpu,
        Reason::GameVersion => words.game_version,
        Reason::OtherMod => words.other_mod,
        Reason::Error => words.after_error,
        Reason::Verify => VERIFY,
    }
}

fn warning() -> &'static str {
    Status::Warning.tag().expect("a warning has its colour")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_says_how_it_works_in_part_in_yellow_and_nothing_while_off() {
        let english = words(None);
        assert_eq!(
            in_menu(State::On, english).as_deref(),
            Some("Physics speed-up: works")
        );
        assert_eq!(
            in_menu(State::Partial(Reason::Cpu), english).as_deref(),
            Some("Physics speed-up: #fec72eworks in part (no AVX2/FMA3)")
        );
        assert_eq!(in_menu(State::Off, english), None);
    }

    #[test]
    fn the_readout_says_on_partial_or_off_with_the_games_tags() {
        let german = words(Some("German"));
        assert_eq!(in_readout(State::On, german), "Physikbeschleunigung: #{ON}");
        assert_eq!(
            in_readout(State::Off, german),
            "Physikbeschleunigung: #fec72e#{OFF}"
        );
        assert_eq!(
            in_readout(State::Partial(Reason::OtherMod), german),
            "Physikbeschleunigung: #fec72eTeilweise (anderer Mod)"
        );
        assert_eq!(
            in_readout(State::Partial(Reason::Verify), german),
            "Physikbeschleunigung: #fec72eTeilweise (mode=verify)"
        );
    }

    #[test]
    fn each_language_folder_has_its_words_and_any_other_reads_english() {
        assert_eq!(label(Some("Russian")), "Ускорение физики");
        assert_eq!(label(Some("Ukrainian")), ENGLISH.label);
        assert_eq!(
            label(Some("german")),
            ENGLISH.label,
            "the folder names are capitalised"
        );
        assert_eq!(label(None), ENGLISH.label);
        // The game's eleven folders in `Data/Gui/Language`, each listed once.
        let folders: Vec<&str> = WORDS.iter().map(|(name, _)| *name).collect();
        assert_eq!(folders, language::FOLDERS);
    }

    #[test]
    fn no_word_is_empty_or_holds_markup_or_a_line_break() {
        for (language, words) in &WORDS {
            for word in [
                words.label,
                words.works,
                words.works_in_part,
                words.partial,
                words.no_cpu,
                words.game_version,
                words.other_mod,
                words.after_error,
            ] {
                assert!(!word.is_empty(), "{language}");
                assert!(!word.contains('#'), "{language}: {word}");
                assert!(!word.contains('\n'), "{language}: {word}");
            }
            assert!(words.no_cpu.contains("AVX2/FMA3"), "{language}");
        }
    }
}
