//! Community skins: outfit pieces that players make and publish as their own Steam Workshop items.
//!
//! A Workshop item with a `retrofit_skin.json` ([`manifest`]) in its root is a skin. Each piece names rend files inside
//! the item's folder ([`rend`]) and gets a uuid derived from the item's Workshop id and the piece's index in the list
//! ([`uuid`]), so authors never pick uuids and two items can never collide. [`scan`] walks the Workshop folder,
//! [`files`] checks one item on disk, and [`check`] turns that into a report for authors (`retrofit-skin-check`).
//!
//! The crate has no game or Windows code and no `unsafe`. Whatever the files contain, the result is either a skin
//! within [`limits`] or a refusal with a reason.

#![forbid(unsafe_code)]

pub mod check;
pub mod files;
pub mod limits;
pub mod manifest;
mod notes;
mod png;
pub mod quarantine;
pub mod rend;
pub mod scan;
pub mod slot;
pub mod stamp;
mod texture;
pub mod uuid;

#[cfg(test)]
mod fuzz;
