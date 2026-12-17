//! The Keep Advanced On/Off row on the Gameplay page (`option_rows::on_off`). On holds the level, Off lets the game
//! drop it again.

use std::path::Path;
use std::sync::OnceLock;

use super::labels;
use crate::config::{self, PhysicsLevel};
use crate::hooks::option_rows::on_off::{Feature, RowMaker, Switch};
use crate::hooks::option_rows::{self, Row};

pub(crate) struct LevelRow;

impl Feature for LevelRow {
    const SWITCH: Switch = Switch {
        row: Row::Level,
        key: c"RetrofitPhysicsLevel",
        label: labels::current,
        is_on: super::is_kept,
        set: super::set_kept,
        save,
        closed: None,
    };

    fn maker() -> &'static OnceLock<RowMaker> {
        static MAKER: OnceLock<RowMaker> = OnceLock::new();
        &MAKER
    }
}

fn save(ini: &Path) {
    let ini = ini.to_path_buf();
    option_rows::save(Row::Level, move || {
        let level = if super::is_kept() {
            PhysicsLevel::Keep
        } else {
            PhysicsLevel::Auto
        };
        option_rows::saved_line(
            Row::Level,
            level.name(),
            config::store_physics_level(&ini, level),
        )
    });
}
