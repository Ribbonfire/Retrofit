//! Where things are in the game's binaries.

pub mod build;
pub mod bullet;
pub mod discover;
pub mod image;
pub mod joints;
pub mod lua;
pub mod rtti;
pub mod tick;

#[cfg(test)]
pub(crate) mod stored_exe;
#[cfg(test)]
pub(crate) mod test_image;
