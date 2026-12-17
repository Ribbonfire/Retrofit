//! The community skins On/Off row on the Display page (`option_rows::on_off`), the same switch as the tag on the
//! Outfit card in the MODS panel. The options can also be opened inside a world, where a click re-dresses its players
//! (`pieces::show_skins`).

mod labels;

use std::path::Path;
use std::sync::OnceLock;

use super::pieces;
use crate::hooks::option_rows::Row;
use crate::hooks::option_rows::on_off::{Feature, RowMaker, Switch};
use crate::hooks::part_switches;

pub(crate) struct SkinsRow;

impl Feature for SkinsRow {
    const SWITCH: Switch = Switch {
        row: Row::Skins,
        key: c"RetrofitCommunitySkins",
        label: labels::current,
        is_on: pieces::skins_shown,
        set,
        save,
        closed: None,
    };

    fn maker() -> &'static OnceLock<RowMaker> {
        static MAKER: OnceLock<RowMaker> = OnceLock::new();
        &MAKER
    }
}

fn set(shown: bool) -> bool {
    pieces::show_skins(shown);
    true
}

fn save(ini: &Path) {
    part_switches::save_skins(Row::Skins, ini);
}
