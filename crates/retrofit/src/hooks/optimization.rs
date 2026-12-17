//! Performance work: the replacement physics solver and the passes around it, the motor hold, and LuaJIT. Together
//! they make up `features::Part::Optimization`.

pub mod body_index;
pub mod copy_upper;
pub mod formation;
pub mod island_manifolds;
pub mod jform_locate;
pub mod lua_jit;
pub mod motor_sender;
pub mod motor_wake;
pub mod solve_mlcp;
#[cfg(test)]
mod test_choices;
pub mod tree_pairs;
pub mod trigger_contacts;
pub mod trigger_pairs;
pub mod unformed;
