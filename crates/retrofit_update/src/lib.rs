//! The contract between Retrofit's loader, its core and its setup.
//!
//! Retrofit ships in two parts: a small loader, `DLLModules\retrofit.dll`, which only the setup replaces, and the
//! core, `DLLModules\Retrofit\<version>\retrofit_core.dll`, which the updater may replace. This crate holds what all
//! three must agree on: the file [`layout`], which installed version runs and when it falls back to the previous one
//! ([`slots`], [`trial`]), the loader-to-core [`abi`], the update [`manifest`] and its signature ([`verify`]), the
//! Workshop item the core is delivered through ([`workshop`]), and taking over an install of VSRCore, Retrofit's name
//! before 0.5.4 ([`predecessor`]).

pub mod abi;
pub mod access;
pub mod build_mark;
pub mod core_file;
pub mod disk;
pub mod layout;
pub mod log_time;
pub mod manifest;
pub mod predecessor;
pub mod sha256;
pub mod slots;
pub mod start_note;
pub mod test_build;
pub mod tester;
pub mod trial;
pub mod verify;
pub mod version;
pub mod workshop;
