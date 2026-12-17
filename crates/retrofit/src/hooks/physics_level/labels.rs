//! The label of the Keep Advanced row in each game language (`on_off::labels`).

use crate::hooks::option_rows::on_off::labels::Labels;

const LABELS: Labels = Labels {
    english: "Keep Advanced (Retrofit)",
    others: [
        ("Brazilian", "Manter Avançado (Retrofit)"),
        ("Chinese", "保持高级 (Retrofit)"),
        ("French", "Garder Avancé (Retrofit)"),
        ("German", "Fortgeschritten halten (Retrofit)"),
        ("Italian", "Mantieni Avanzata (Retrofit)"),
        ("Japanese", "詳細を維持 (Retrofit)"),
        ("Korean", "고급 유지 (Retrofit)"),
        ("Polish", "Utrzymaj Zaawansowany (Retrofit)"),
        ("Russian", "Держать «Улучшенную» (Retrofit)"),
        ("Spanish", "Mantener Avanzado (Retrofit)"),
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
