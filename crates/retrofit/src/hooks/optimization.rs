//! Performance work: the replacement physics solver and the passes around it, the motor hold, and LuaJIT. Together
//! they make up `features::Part::Optimization`.

pub mod body_index;
pub mod buoyancy;
pub mod cell_search;
pub mod copy_upper;
pub mod formation;
pub mod ignored_touch;
pub mod impulse_queue;
pub mod island_manifolds;
pub mod jform_locate;
mod kinds;
pub mod lift_aim;
pub mod lift_place;
pub mod light_place;
pub mod lua_jit;
pub mod motor_sender;
pub mod motor_wake;
pub mod part_cull;
pub mod row_solve;
pub mod sensor_keep;
pub mod solve_mlcp;
#[cfg(test)]
mod test_choices;
pub mod texture_mark;
pub mod thruster_ray;
pub mod tree_insert;
pub mod tree_pairs;
pub mod trigger_contacts;
pub mod trigger_once;
pub mod trigger_pairs;
pub mod trigger_walk;
pub mod unformed;
pub mod weld_aim;
