//! The community skins row's label (`on_off::labels`).

use crate::hooks::option_rows::on_off::labels::Labels;

const LABELS: Labels = Labels {
    english: "Community Skins (Retrofit)",
    others: [
        ("Brazilian", "Skins da comunidade (Retrofit)"),
        ("Chinese", "社区皮肤 (Retrofit)"),
        ("French", "Skins de la communauté (Retrofit)"),
        ("German", "Community-Skins (Retrofit)"),
        ("Italian", "Skin della community (Retrofit)"),
        ("Japanese", "コミュニティスキン (Retrofit)"),
        ("Korean", "커뮤니티 스킨 (Retrofit)"),
        ("Polish", "Skórki społeczności (Retrofit)"),
        ("Russian", "Скины сообщества (Retrofit)"),
        ("Spanish", "Skins de la comunidad (Retrofit)"),
    ],
};

pub fn current() -> &'static str {
    LABELS.current()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_names_retrofit_and_has_no_mygui_markup() {
        LABELS.check();
    }
}
