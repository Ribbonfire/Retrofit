//! The game's languages, and a test build's header line in each.

use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

/// The 11 languages Scrap Mechanic ships in `Data/Gui/Language/languages.json`; any other Windows UI language falls
/// back to English, matching the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameLanguage {
    English,
    Brazilian,
    Chinese,
    French,
    German,
    Italian,
    Japanese,
    Korean,
    Polish,
    Russian,
    Spanish,
}

impl GameLanguage {
    /// Maps a Windows `LANGID` (as returned by `GetUserDefaultUILanguage`) to one of the game's 11 languages.
    pub fn from_windows_lang_id(lang_id: u16) -> Self {
        let primary = lang_id & 0x03ff;
        let sub = lang_id >> 10;
        match primary {
            0x04 => Self::Chinese,
            0x07 => Self::German,
            0x0a => Self::Spanish,
            0x0c => Self::French,
            0x10 => Self::Italian,
            0x11 => Self::Japanese,
            0x12 => Self::Korean,
            0x15 => Self::Polish,
            // `languages.json` maps pt-BR to Brazilian and European Portuguese to English.
            0x16 if sub == 0x01 => Self::Brazilian,
            0x19 => Self::Russian,
            _ => Self::English,
        }
    }

    pub fn from_system_ui() -> Self {
        // SAFETY: `GetUserDefaultUILanguage` takes no arguments and returns the calling user's UI LANGID.
        Self::from_windows_lang_id(unsafe { GetUserDefaultUILanguage() })
    }

    /// A test build's one-line header in this language: who it was made for (when `name` is given) and not to share
    /// it.
    pub fn test_tagline(self, name: Option<&str>) -> String {
        match (self, name) {
            (Self::English, Some(name)) => format!("Test build for {name} · do not share"),
            (Self::English, None) => "Test build · do not share".to_owned(),
            (Self::Brazilian, Some(name)) => {
                format!("Versão de teste para {name} · não compartilhar")
            }
            (Self::Brazilian, None) => "Versão de teste · não compartilhar".to_owned(),
            (Self::Chinese, Some(name)) => format!("{name} 专用测试版 · 请勿分享"),
            (Self::Chinese, None) => "测试版 · 请勿分享".to_owned(),
            (Self::French, Some(name)) => format!("Version de test pour {name} · ne pas partager"),
            (Self::French, None) => "Version de test · ne pas partager".to_owned(),
            (Self::German, Some(name)) => format!("Testversion für {name} · nicht weitergeben"),
            (Self::German, None) => "Testversion · nicht weitergeben".to_owned(),
            (Self::Italian, Some(name)) => format!("Build di test per {name} · non condividere"),
            (Self::Italian, None) => "Build di test · non condividere".to_owned(),
            (Self::Japanese, Some(name)) => format!("{name} 向けテストビルド · 共有禁止"),
            (Self::Japanese, None) => "テストビルド · 共有禁止".to_owned(),
            (Self::Korean, Some(name)) => format!("{name}용 테스트 빌드 · 공유 금지"),
            (Self::Korean, None) => "테스트 빌드 · 공유 금지".to_owned(),
            (Self::Polish, Some(name)) => format!("Wersja testowa dla {name} · nie udostępniaj"),
            (Self::Polish, None) => "Wersja testowa · nie udostępniaj".to_owned(),
            (Self::Russian, Some(name)) => {
                format!("Тестовая сборка для {name} · не делиться")
            }
            (Self::Russian, None) => "Тестовая сборка · не делиться".to_owned(),
            (Self::Spanish, Some(name)) => format!("Versión de prueba para {name} · no compartir"),
            (Self::Spanish, None) => "Versión de prueba · no compartir".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::GameLanguage;

    #[test]
    fn maps_all_eleven_game_languages_and_falls_back_to_english() {
        assert_eq!(
            GameLanguage::from_windows_lang_id(0x0409),
            GameLanguage::English
        );
        assert_eq!(
            GameLanguage::from_windows_lang_id(0x0416),
            GameLanguage::Brazilian
        );
        assert_eq!(
            GameLanguage::from_windows_lang_id(0x0816),
            GameLanguage::English
        );
        assert_eq!(
            GameLanguage::from_windows_lang_id(0x0804),
            GameLanguage::Chinese
        );
        assert_eq!(
            GameLanguage::from_windows_lang_id(0x0404),
            GameLanguage::Chinese
        );
        assert_eq!(
            GameLanguage::from_windows_lang_id(0x040c),
            GameLanguage::French
        );
        assert_eq!(
            GameLanguage::from_windows_lang_id(0x0407),
            GameLanguage::German
        );
        assert_eq!(
            GameLanguage::from_windows_lang_id(0x0410),
            GameLanguage::Italian
        );
        assert_eq!(
            GameLanguage::from_windows_lang_id(0x0411),
            GameLanguage::Japanese
        );
        assert_eq!(
            GameLanguage::from_windows_lang_id(0x0412),
            GameLanguage::Korean
        );
        assert_eq!(
            GameLanguage::from_windows_lang_id(0x0415),
            GameLanguage::Polish
        );
        assert_eq!(
            GameLanguage::from_windows_lang_id(0x0419),
            GameLanguage::Russian
        );
        assert_eq!(
            GameLanguage::from_windows_lang_id(0x0c0a),
            GameLanguage::Spanish
        );
        // Ukrainian and unknown LANGIDs fall back to English, matching `languages.json`.
        assert_eq!(
            GameLanguage::from_windows_lang_id(0x0422),
            GameLanguage::English
        );
        assert_eq!(
            GameLanguage::from_windows_lang_id(0x0000),
            GameLanguage::English
        );
    }

    #[test]
    fn every_game_language_renders_named_and_nameless_taglines() {
        let all = [
            GameLanguage::English,
            GameLanguage::Brazilian,
            GameLanguage::Chinese,
            GameLanguage::French,
            GameLanguage::German,
            GameLanguage::Italian,
            GameLanguage::Japanese,
            GameLanguage::Korean,
            GameLanguage::Polish,
            GameLanguage::Russian,
            GameLanguage::Spanish,
        ];
        for language in all {
            let named = language.test_tagline(Some("Tester1"));
            let nameless = language.test_tagline(None);
            assert!(named.contains("Tester1"), "{language:?}: {named}");
            assert!(!nameless.is_empty(), "{language:?} nameless empty");
            assert_ne!(named, nameless, "{language:?} identical");
        }
    }
}
