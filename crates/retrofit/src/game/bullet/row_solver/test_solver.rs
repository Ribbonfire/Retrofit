//! A solver object in test memory that points at a test's own arrays, and starting values for tests.

use super::*;
use crate::game::bullet::test_objects::array_over;

pub const BOTH_LIMITS: usize = 0xb07;
pub const LOWER_LIMIT: usize = 0x107;

/// The arrays a test solver points into. Their buffers stay put when the struct moves.
#[derive(Clone)]
pub struct Arrays {
    pub bodies: Vec<SolverBody>,
    pub joints: Vec<SolverRow>,
    pub contacts: Vec<SolverRow>,
    pub frictions: Vec<SolverRow>,
    pub orders: [Vec<i32>; 3],
}

impl SolverBody {
    pub fn with(change: [f32; 8], inverse_mass: f32) -> Self {
        Self {
            _pose: [0.0; 16],
            change,
            _factors: [1.0; 8],
            inverse_mass: [inverse_mass, inverse_mass, inverse_mass, 0.0],
            _rest: [0.0; 28],
        }
    }
}

impl SolverRow {
    pub fn between(body_a: i32, body_b: i32) -> Self {
        Self {
            angular_a: [0.0; 4],
            normal_a: [0.0; 4],
            angular_b: [0.0; 4],
            normal_b: [0.0; 4],
            turn_a: [0.0; 4],
            turn_b: [0.0; 4],
            _push: [0.0; 4],
            impulse: [0.0; 4],
            friction: 0.0,
            inverse_diagonal: 1.0,
            rhs: 0.0,
            cfm: 0.0,
            low: 0.0,
            high: 1.0e10,
            _rhs_push: [0; 4],
            iterations: i32::MAX,
            contact: 0,
            body_a,
            body_b,
            _end: [0; 2],
        }
    }
}

impl SolverInfo {
    pub fn with(iterations: i32, mode: i32, enough: f32) -> Self {
        Self {
            _head: [0; 5],
            iterations,
            _middle: [0; 12],
            mode,
            _more: [0; 4],
            enough,
        }
    }
}

impl RowSolver {
    pub fn over(arrays: &mut Arrays, vtable: &[usize; 14], most_iterations: i32) -> Self {
        let [joint_order, contact_order, friction_order] = &mut arrays.orders;
        Self {
            vtable: vtable.as_ptr(),
            bodies: array_over(&mut arrays.bodies),
            contacts: array_over(&mut arrays.contacts),
            joints: array_over(&mut arrays.joints),
            frictions: array_over(&mut arrays.frictions),
            rolling: array_over(&mut Vec::new()),
            contact_order: array_over(contact_order),
            joint_order: array_over(joint_order),
            friction_order: array_over(friction_order),
            _sizes: [0; 4],
            most_iterations,
            _between: [0; 9],
            both_limits: BOTH_LIMITS,
            lower_limit: LOWER_LIMIT,
            _more: [0; 3],
            residual: -1.0,
        }
    }

    pub fn residual(&self) -> f32 {
        self.residual
    }

    /// Adds `more` to the solver's body count. A negative number leaves rows naming bodies past the end.
    pub fn count_bodies(&mut self, more: i32) {
        self.bodies.size += more;
    }
}
