//! The code Retrofit runs at the places it hooks in the game. Each part of Retrofit (`features::Part`) has a module
//! of its own here; the rest is shared between parts, or is a row or line that belongs to no single part.

pub mod alert;
pub mod content_folder;
pub mod game_popup;
mod install_error;
pub mod main_menu;
pub mod maps;
pub mod menu_line;
pub mod mods_menu;
pub mod msvc;
pub mod mygui;
pub mod optimization;
pub mod option_rows;
pub mod outbox;
pub mod outfit;
pub mod part_switches;
pub mod physics_level;
pub mod popup;
pub mod readout;
pub mod speed_up_row;
mod speed_up_text;
pub mod visit;

pub use self::install_error::InstallError;
