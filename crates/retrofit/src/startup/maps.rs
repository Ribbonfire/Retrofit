//! The Maps part (`features::Part::Maps`): big maps and the editor changes, each logged as it goes in.

mod big_maps;
mod editor_play;
mod tile_builder;
mod tile_play;

use std::path::Path;

use retrofit_update::layout;

#[cfg(test)]
use super::test_game;
use super::{Game, missing_reason, watch};
use crate::config::Config;
use crate::module::Pinned;

/// Installs big maps and the editor changes, each under its own ini key. `modules_dir` is `DLLModules`, which holds
/// Retrofit's folder.
pub fn install(pinned: &Pinned, game: &Game, config: &Config, modules_dir: &Path) {
    big_maps::install(pinned, game, config.big_maps, config.editor_draw_distance);
    let folder = layout::folder(modules_dir);
    let editor_play_in = editor_play::install(game, config.editor_play, &folder);
    tile_builder::install(game, config.tile_builder);
    tile_play::install(game, config.tile_play, editor_play_in, &folder);
}
