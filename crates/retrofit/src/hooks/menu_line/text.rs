//! The menu line's text: "Retrofit" and this core's version, then the physics speed-up state in the game's language
//! (`speed_up_text::in_menu`, omitted while the speed-up is off). A test build adds a notice in the warning yellow
//! naming whom it was built for and asking not to share it.

use std::ffi::CString;

use crate::hooks::readout::status::Status;
use crate::hooks::speed_up_text;
use crate::language;
use crate::speed_up::state::State;

/// The test build notice. `recipient` is set when the build's signed notice names someone
/// (`retrofit_update::test_build`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestNotice {
    pub recipient: Option<String>,
}

/// "Test build for {name}, do not share" in one language.
struct TestWords {
    /// The text before and after the name.
    named: [&'static str; 2],
    unnamed: &'static str,
}

/// The notice for each of the game's language folders. Any other language falls back to English.
static TEST_BUILD: [(&str, TestWords); 11] = [
    (
        "Brazilian",
        TestWords {
            named: ["Versão de teste para ", ", não compartilhe"],
            unnamed: "Versão de teste, não compartilhe",
        },
    ),
    (
        "Chinese",
        TestWords {
            named: ["", " 的测试版，请勿分享"],
            unnamed: "测试版，请勿分享",
        },
    ),
    ("English", ENGLISH_TEST_BUILD),
    (
        "French",
        TestWords {
            named: ["Version de test pour ", ", ne pas partager"],
            unnamed: "Version de test, ne pas partager",
        },
    ),
    (
        "German",
        TestWords {
            named: ["Testversion für ", ", nicht weitergeben"],
            unnamed: "Testversion, nicht weitergeben",
        },
    ),
    (
        "Italian",
        TestWords {
            named: ["Versione di prova per ", ", non condividere"],
            unnamed: "Versione di prova, non condividere",
        },
    ),
    (
        "Japanese",
        TestWords {
            named: ["", " 専用テスト版、共有しないでください"],
            unnamed: "テスト版、共有しないでください",
        },
    ),
    (
        "Korean",
        TestWords {
            named: ["", " 전용 테스트 빌드, 공유하지 마세요"],
            unnamed: "테스트 빌드, 공유하지 마세요",
        },
    ),
    (
        "Polish",
        TestWords {
            named: ["Wersja testowa dla ", ", nie udostępniaj"],
            unnamed: "Wersja testowa, nie udostępniaj",
        },
    ),
    (
        "Russian",
        TestWords {
            named: ["Тестовая сборка для ", ", не распространять"],
            unnamed: "Тестовая сборка, не распространять",
        },
    ),
    (
        "Spanish",
        TestWords {
            named: ["Versión de prueba para ", ", no compartir"],
            unnamed: "Versión de prueba, no compartir",
        },
    ),
];
const ENGLISH_TEST_BUILD: TestWords = TestWords {
    named: ["Test build for ", ", do not share"],
    unnamed: "Test build, do not share",
};

/// Builds the line for the speed-up state, if any, in `language` (a folder name as returned by `language::saved`),
/// followed by the `test` build's notice, if any.
pub(super) fn line(
    speed_up: Option<State>,
    language: Option<&str>,
    test: Option<&TestNotice>,
) -> CString {
    let version = env!("CARGO_PKG_VERSION");
    let mut line = format!("Retrofit {version}");
    let words = speed_up_text::words(language);
    if let Some(said) = speed_up.and_then(|state| speed_up_text::in_menu(state, words)) {
        line.push_str(&format!(". {said}"));
    }
    if let Some(test) = test {
        let warning = Status::Warning.tag().expect("a warning has its colour");
        line.push_str(&format!(". {warning}{}", test_words(language, test)));
    }
    CString::new(line).expect("words, names and tags hold no NUL")
}

fn test_words(language: Option<&str>, test: &TestNotice) -> String {
    let words = language::pick(&TEST_BUILD, language).unwrap_or(&ENGLISH_TEST_BUILD);
    match &test.recipient {
        Some(recipient) => format!("{}{recipient}{}", words.named[0], words.named[1]),
        None => words.unnamed.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speed_up::state::Reason;

    #[test]
    fn the_line_names_retrofit_and_its_version_and_says_how_the_speed_up_works_and_nothing_while_it_is_off()
     {
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(
            line(Some(State::On), Some("English"), None).to_str(),
            Ok(format!("Retrofit {version}. Physics speed-up: works").as_str())
        );
        assert_eq!(
            line(Some(State::Partial(Reason::Cpu)), Some("German"), None).to_str(),
            Ok(format!(
                "Retrofit {version}. Physikbeschleunigung: #fec72eteilweise aktiv (kein AVX2/FMA3)"
            )
            .as_str())
        );
        let quiet = format!("Retrofit {version}");
        assert_eq!(
            line(Some(State::Off), Some("English"), None).to_str(),
            Ok(quiet.as_str())
        );
        assert_eq!(
            line(None, Some("English"), None).to_str(),
            Ok(quiet.as_str())
        );
    }

    #[test]
    fn a_line_with_nothing_of_the_speed_up_still_says_the_test_build() {
        let version = env!("CARGO_PKG_VERSION");
        let unnamed = TestNotice { recipient: None };
        assert_eq!(
            line(None, Some("English"), Some(&unnamed)).to_str(),
            Ok(format!("Retrofit {version}. #fec72eTest build, do not share").as_str())
        );
    }

    #[test]
    fn a_test_build_says_for_whom_and_not_to_share_in_yellow_in_the_games_language() {
        let version = env!("CARGO_PKG_VERSION");
        let named = TestNotice {
            recipient: Some("Tester1".to_owned()),
        };
        assert_eq!(
            line(Some(State::On), Some("English"), Some(&named)).to_str(),
            Ok(format!(
                "Retrofit {version}. Physics speed-up: works. #fec72eTest build for Tester1, do not share"
            )
            .as_str())
        );
        assert_eq!(
            test_words(Some("Russian"), &named),
            "Тестовая сборка для Tester1, не распространять"
        );
        assert_eq!(
            test_words(Some("Japanese"), &named),
            "Tester1 専用テスト版、共有しないでください"
        );
        let unnamed = TestNotice { recipient: None };
        assert_eq!(
            test_words(Some("Polish"), &unnamed),
            "Wersja testowa, nie udostępniaj"
        );
        assert_eq!(
            test_words(Some("Ukrainian"), &unnamed),
            "Test build, do not share"
        );
    }

    #[test]
    fn the_test_words_cover_the_games_eleven_language_folders_as_the_speed_up_label_does() {
        let folders: Vec<&str> = TEST_BUILD.iter().map(|(name, _)| *name).collect();
        assert_eq!(folders, language::FOLDERS);
    }
}
