//! An On/Off row's label in the game's language (`crate::language`), falling back to English. Labels are plain
//! captions without `#`, which MyGUI would read as a colour code or a tag, so no game language file is needed or
//! changed. Every label ends in "(Retrofit)", the way mod menus name the mod a row belongs to.

use crate::language;

/// The English label, then each of the game's other language folders with its label.
pub(crate) struct Labels {
    pub(crate) english: &'static str,
    pub(crate) others: [(&'static str, &'static str); 10],
}

impl Labels {
    /// The label for the language in the game's last saved settings, read each time the page is built.
    pub(crate) fn current(&self) -> &'static str {
        self.in_language(language::saved().as_deref())
    }

    fn in_language(&self, language: Option<&str>) -> &'static str {
        language::pick(&self.others, language).unwrap_or(&self.english)
    }

    /// Fails unless every game language has a label, and each names Retrofit and is plain text.
    #[cfg(test)]
    pub(crate) fn check(&self) {
        let mut folders = self.others.map(|(language, _)| language).to_vec();
        folders.push("English");
        folders.sort_unstable();
        assert_eq!(folders, language::FOLDERS);
        for (language, label) in self.others.into_iter().chain([("English", self.english)]) {
            assert!(label.ends_with(" (Retrofit)"), "{language}");
            assert!(!label.contains('#'), "{language}");
            assert!(!label.contains('\0'), "{language}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_language_folder_has_its_label_and_any_other_reads_english() {
        let labels = Labels {
            english: "English's",
            others: [("German", "German's"); 10],
        };
        assert_eq!(labels.in_language(Some("German")), "German's");
        assert_eq!(labels.in_language(Some("English")), "English's");
        assert_eq!(labels.in_language(Some("Ukrainian")), "English's");
        assert_eq!(
            labels.in_language(Some("german")),
            "English's",
            "the folder names are capitalised"
        );
        assert_eq!(labels.in_language(None), "English's");
    }
}
