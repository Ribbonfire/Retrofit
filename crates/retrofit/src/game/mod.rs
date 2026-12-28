//! Where things are in the game's binaries.

pub mod build;
pub mod bullet;
pub mod buoyancy;
pub mod creation;
pub mod cull;
pub mod discover;
pub mod image;
pub mod joints;
pub mod lift;
pub mod lua;
pub mod rtti;
pub mod tick;

#[cfg(test)]
pub(crate) mod stored_exe;
#[cfg(test)]
pub(crate) mod test_image;
