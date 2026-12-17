//! The On/Off row on the Gameplay page that switches the physics speed-ups (`crate::speed_up`), placed under the
//! physics level row. The setting is stored per world (`speed_up::worlds`); the speed-ups are turned off for every
//! world from their card in the MODS panel.

use std::sync::OnceLock;

use crate::hooks::option_rows::Row;
use crate::hooks::option_rows::on_off::labels::Labels;
use crate::hooks::option_rows::on_off::{Feature, RowMaker, Switch};
use crate::speed_up;

/// The row's label: the menu line's wording (`speed_up_text`) followed by "(Retrofit)".
const LABELS: Labels = Labels {
    english: "Physics speed-up (Retrofit)",
    others: [
        ("Brazilian", "Aceleração da física (Retrofit)"),
        ("Chinese", "物理加速 (Retrofit)"),
        ("French", "Accélération de la physique (Retrofit)"),
        ("German", "Physikbeschleunigung (Retrofit)"),
        ("Italian", "Accelerazione della fisica (Retrofit)"),
        ("Japanese", "物理演算の高速化 (Retrofit)"),
        ("Korean", "물리 가속 (Retrofit)"),
        ("Polish", "Przyspieszenie fizyki (Retrofit)"),
        ("Russian", "Ускорение физики (Retrofit)"),
        ("Spanish", "Aceleración de la física (Retrofit)"),
    ],
};

pub(crate) struct SpeedUpRow;

impl Feature for SpeedUpRow {
    const SWITCH: Switch = Switch {
        row: Row::SpeedUp,
        key: c"RetrofitSpeedUp",
        label,
        is_on: speed_up::is_on,
        set: speed_up::set,
        save: speed_up::worlds::row_switched,
        closed: None,
    };

    fn maker() -> &'static OnceLock<RowMaker> {
        static MAKER: OnceLock<RowMaker> = OnceLock::new();
        &MAKER
    }
}

fn label() -> &'static str {
    LABELS.current()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_names_retrofit_and_has_no_mygui_markup() {
        LABELS.check();
    }

    #[test]
    fn each_label_is_the_menu_lines_words_with_whose_row_it_is() {
        for language in crate::language::FOLDERS {
            let row = LABELS
                .others
                .iter()
                .find(|(name, _)| *name == language)
                .map_or(LABELS.english, |(_, label)| *label);
            let line = crate::hooks::speed_up_text::label(Some(language));
            assert_eq!(row, format!("{line} (Retrofit)"), "{language}");
        }
    }
}
