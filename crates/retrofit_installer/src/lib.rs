//! The Retrofit setup without its window.
//!
//! The setup finds the game ([`game`], [`steam`]), surveys its folder ([`survey`]), works out what an install, update
//! or uninstall changes there ([`plan`]) and applies that with rollback ([`apply`]) inside a pinned folder
//! ([`pinned`]), keeping a record of the files it writes ([`record`]); slots.txt and the licence text are left out of
//! the record on purpose. [`tree`] names Retrofit's own folder of versions. `cargo xtask deploy` uses this crate to
//! find the game as well.

pub mod apply;
pub mod game;
pub mod noted;
pub mod pinned;
pub mod plan;
pub mod record;
pub mod steam;
pub mod survey;
pub mod tree;
pub mod version_info;
