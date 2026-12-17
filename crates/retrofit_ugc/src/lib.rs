//! The Workshop side of the MODS panel. It lists the player's subscribed items newest first ([`listing`]), looks up
//! their authors' names ([`names`]) and does both in one pass ([`reading`]). It also reads and casts the player's
//! vote, unsubscribes ([`request`]) and opens an item's page in the Steam overlay. The order of the panel's Workshop
//! section ([`order`]), the text of its cards ([`card`]) and the section as a whole ([`section`]) are built here too.
//!
//! Steam is reached only through the [`steam::Steam`] trait, which the game's DLL implements over the Steamworks flat
//! API and the tests implement with a fake. Every call is a non-blocking poll on the game's thread: a call result is
//! checked once a frame until Steam has it or the wait runs out. Nothing here sleeps, spawns threads or registers
//! callbacks.

#![forbid(unsafe_code)]

pub mod card;
pub mod item;
pub mod listing;
pub mod names;
pub mod order;
pub mod reading;
pub mod request;
pub mod section;
pub mod steam;

#[cfg(any(test, feature = "fake"))]
pub mod fake;
