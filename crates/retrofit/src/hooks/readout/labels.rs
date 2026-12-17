//! The readout row's label and item captions in the game's language (`crate::language`), falling back to English.
//!
//! The first item is the game's own "Off" tag, which MyGUI replaces with the game's word for it in every language.
//! The label and the other two items are ours: plain text with no `#`, which MyGUI would read as a colour code or a
//! tag. Labels follow the game's capitalisation of its own option labels in each language, and "(Retrofit)" marks
//! whose row it is.

use std::ffi::CStr;

use crate::language;

/// A row's captions for one language.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Captions {
    pub(super) label: &'static CStr,
    /// The items Off, Simple and Detailed, in that order.
    pub(super) items: [&'static CStr; 3],
}

/// The game's tag for "Off", as shown by its own On/Off and dropdown rows.
const OFF: &CStr = c"#{MENU_OPTION_OFF}";

const ENGLISH: Captions = captions(c"Performance Readout (Retrofit)", c"Simple", c"Detailed");

/// The game's language folder names and the captions for each.
static CAPTIONS: [(&str, Captions); 11] = [
    (
        "Brazilian",
        captions(
            c"Indicador de desempenho (Retrofit)",
            c"Simples",
            c"Detalhado",
        ),
    ),
    (
        "Chinese",
        captions(c"性能显示 (Retrofit)", c"简单", c"详细"),
    ),
    ("English", ENGLISH),
    (
        "French",
        captions(
            c"Indicateur de performances (Retrofit)",
            c"Simple",
            c"Détaillé",
        ),
    ),
    (
        "German",
        captions(c"Leistungsanzeige (Retrofit)", c"Einfach", c"Detailliert"),
    ),
    (
        "Italian",
        captions(
            c"Indicatore delle prestazioni (Retrofit)",
            c"Semplice",
            c"Dettagliato",
        ),
    ),
    (
        "Japanese",
        captions(c"パフォーマンス表示 (Retrofit)", c"シンプル", c"詳細"),
    ),
    (
        "Korean",
        captions(c"성능 표시 (Retrofit)", c"간단", c"상세"),
    ),
    (
        "Polish",
        captions(c"Wskaźnik wydajności (Retrofit)", c"Prosty", c"Szczegółowy"),
    ),
    (
        "Russian",
        captions(
            c"Индикатор производительности (Retrofit)",
            c"Простой",
            c"Подробный",
        ),
    ),
    (
        "Spanish",
        captions(
            c"Indicador de rendimiento (Retrofit)",
            c"Simple",
            c"Detallado",
        ),
    ),
];

const fn captions(
    label: &'static CStr,
    simple: &'static CStr,
    detailed: &'static CStr,
) -> Captions {
    Captions {
        label,
        items: [OFF, simple, detailed],
    }
}

/// The captions for the language in the game's last saved settings, read each time the page is built.
pub(super) fn current() -> &'static Captions {
    captions_for(language::saved().as_deref())
}

fn captions_for(language: Option<&str>) -> &'static Captions {
    language::pick(&CAPTIONS, language).unwrap_or(&ENGLISH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_language_folder_has_its_texts_and_any_other_reads_english() {
        let german = captions_for(Some("German"));
        assert_eq!(german.label, c"Leistungsanzeige (Retrofit)");
        assert_eq!(german.items, [OFF, c"Einfach", c"Detailliert"]);
        assert_eq!(captions_for(Some("English")), &ENGLISH);
        assert_eq!(captions_for(Some("Ukrainian")), &ENGLISH);
        assert_eq!(
            captions_for(Some("german")),
            &ENGLISH,
            "the folder names are capitalised"
        );
        assert_eq!(captions_for(None), &ENGLISH);
    }

    #[test]
    fn every_label_names_retrofit_and_only_the_games_tag_has_markup() {
        for (language, texts) in &CAPTIONS {
            let label = texts.label.to_str().expect("UTF-8");
            assert!(label.ends_with(" (Retrofit)"), "{language}");
            assert_eq!(texts.items[0], OFF, "{language}");
            for text in [texts.label, texts.items[1], texts.items[2]] {
                let text = text.to_str().expect("UTF-8");
                assert!(!text.contains('#'), "{language}: {text}");
                assert!(!text.contains("\\n"), "{language}: {text}");
            }
            let [_, simple, detailed] = texts.items;
            assert_ne!(simple, detailed, "{language}");
        }
    }
}
