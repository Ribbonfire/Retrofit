//! Reading files from untrusted mods. Community skins are loaded through this crate.
//!
//! It has a strict JSON parser ([`json`]), path resolution confined to a mod's own folder ([`inside`]), size-limited
//! reads ([`read`]), the mod's `localId` ([`mod_id`]) and the capped list of remarks reported back to its author
//! ([`notes`]).

#![forbid(unsafe_code)]

pub mod inside;
pub mod json;
pub mod mod_id;
pub mod notes;
pub mod read;
pub mod uuid;
