//! The speed-ups, Retrofit's Optimization part (`features::Part::Optimization`).

pub mod hold;
pub mod lua_jit;
pub mod solver;
pub mod stack;

#[cfg(test)]
use super::test_game;
use super::{Game, missing_reason, module_file_name, watch};
