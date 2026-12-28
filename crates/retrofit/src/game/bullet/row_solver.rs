//! `btSequentialImpulseConstraintSolver` as laid out in Scrap Mechanic's exe: the bodies and rows of one solve, and the
//! settings that decide how many iterations run over them.
//!
//! Discovery checks the digests of the solver's setup, its iterations function, its single iteration and the row
//! functions, which between them cover every offset declared here.

use std::ffi::c_void;
use std::mem::offset_of;
use std::slice;

use super::AlignedArray;

/// Vtable slots of the solver: the split-impulse solve, a single iteration, and all iterations.
pub const SPLIT_IMPULSE_SLOT: usize = 9;
pub const ITERATION_SLOT: usize = 11;
pub const ITERATIONS_SLOT: usize = 13;

/// `btContactSolverInfo` mode bits: `SOLVER_RANDMIZE_ORDER`, and the mode that solves each contact's friction right
/// after the contact.
const RANDOM_ORDER: i32 = 1;
const FRICTION_BETWEEN: i32 = 0x200;

/// `btTypedConstraint`'s vtable slot of `solveConstraintObsolete`, which each iteration calls.
const OBSOLETE_SOLVE_SLOT: usize = 5;

/// `btSolverBody`: the velocity change the rows accumulate, and the inverse mass.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct SolverBody {
    _pose: [f32; 16],
    /// `m_deltaLinearVelocity`, then `m_deltaAngularVelocity`.
    pub change: [f32; 8],
    _factors: [f32; 8],
    pub inverse_mass: [f32; 4],
    _rest: [f32; 28],
}

/// `btSolverConstraint`: one row.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct SolverRow {
    pub angular_a: [f32; 4],
    pub normal_a: [f32; 4],
    pub angular_b: [f32; 4],
    pub normal_b: [f32; 4],
    /// The angular velocity a unit impulse gives each body.
    pub turn_a: [f32; 4],
    pub turn_b: [f32; 4],
    _push: [f32; 4],
    /// `m_appliedImpulse`. The row functions write it to all four lanes.
    pub impulse: [f32; 4],
    pub friction: f32,
    pub inverse_diagonal: f32,
    pub rhs: f32,
    pub cfm: f32,
    pub low: f32,
    pub high: f32,
    _rhs_push: [u32; 4],
    /// For a joint's row, the number of iterations it is solved in.
    pub iterations: i32,
    /// For a friction row, the index of its contact.
    pub contact: i32,
    pub body_a: i32,
    pub body_b: i32,
    _end: [u32; 2],
}

/// The solver object, up to the last field read here.
#[repr(C)]
pub struct RowSolver {
    vtable: *const usize,
    bodies: AlignedArray<SolverBody>,
    contacts: AlignedArray<SolverRow>,
    joints: AlignedArray<SolverRow>,
    frictions: AlignedArray<SolverRow>,
    rolling: AlignedArray<SolverRow>,
    contact_order: AlignedArray<i32>,
    joint_order: AlignedArray<i32>,
    friction_order: AlignedArray<i32>,
    _sizes: [usize; 4],
    /// The largest iteration count any joint asks for.
    most_iterations: i32,
    _between: [u32; 9],
    /// The row function with two limits, and the one with only the lower.
    both_limits: usize,
    lower_limit: usize,
    _more: [u32; 3],
    /// The largest squared residual of the last iteration.
    residual: f32,
}

/// `btContactSolverInfo`, up to the last field read here.
#[repr(C)]
pub struct SolverInfo {
    _head: [u32; 5],
    iterations: i32,
    _middle: [u32; 12],
    mode: i32,
    _more: [u32; 4],
    /// The iterations stop at a residual no larger than this.
    enough: f32,
}

const _: () = {
    assert!(size_of::<SolverBody>() == 0x100);
    assert!(offset_of!(SolverBody, change) == 0x40);
    assert!(offset_of!(SolverBody, inverse_mass) == 0x80);
    assert!(size_of::<SolverRow>() == 0xc0);
    assert!(offset_of!(SolverRow, impulse) == 0x70);
    assert!(offset_of!(SolverRow, friction) == 0x80);
    assert!(offset_of!(SolverRow, low) == 0x90);
    assert!(offset_of!(SolverRow, iterations) == 0xa8);
    assert!(offset_of!(SolverRow, contact) == 0xac);
    assert!(offset_of!(SolverRow, body_a) == 0xb0);
    assert!(offset_of!(RowSolver, contacts) == 0x28);
    assert!(offset_of!(RowSolver, friction_order) == 0xe8);
    assert!(offset_of!(RowSolver, most_iterations) == 0x128);
    assert!(offset_of!(RowSolver, both_limits) == 0x150);
    assert!(offset_of!(RowSolver, lower_limit) == 0x158);
    assert!(offset_of!(RowSolver, residual) == 0x16c);
    assert!(offset_of!(SolverInfo, iterations) == 0x14);
    assert!(offset_of!(SolverInfo, mode) == 0x48);
    assert!(offset_of!(SolverInfo, enough) == 0x5c);
};

/// The arguments of the solver's virtual functions, `this` included.
#[derive(Clone, Copy)]
pub struct SolveCall {
    pub solver: *mut RowSolver,
    pub objects: *mut *mut c_void,
    pub object_count: i32,
    pub manifolds: *mut *mut c_void,
    pub manifold_count: i32,
    pub joints: *mut *mut c_void,
    pub joint_count: i32,
    pub info: *const SolverInfo,
    pub drawer: *mut c_void,
}

/// The signature of `solveGroupCacheFriendlyIterations` and `solveGroupCacheFriendlySplitImpulseIterations`.
pub type IterationsFn = unsafe extern "C-unwind" fn(
    *mut RowSolver,
    *mut *mut c_void,
    i32,
    *mut *mut c_void,
    i32,
    *mut *mut c_void,
    i32,
    *const SolverInfo,
    *mut c_void,
) -> f32;

/// `solveSingleIteration`, which takes the iteration's number after `this` and returns the largest squared residual.
pub type IterationFn = unsafe extern "C-unwind" fn(
    *mut RowSolver,
    i32,
    *mut *mut c_void,
    i32,
    *mut *mut c_void,
    i32,
    *mut *mut c_void,
    i32,
    *const SolverInfo,
    *mut c_void,
) -> f32;

/// How many iterations a solve runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turns {
    pub all: i32,
    /// The iterations that also solve the contacts and their friction.
    pub contacts: i32,
    /// The iterations stop at a residual no larger than this.
    pub enough: f32,
}

impl Turns {
    /// Whether the iterations stop at `residual`. A NaN stops them too.
    pub fn end_at(&self, residual: f32) -> bool {
        residual <= self.enough || residual.is_nan() || self.enough.is_nan()
    }
}

/// The bodies and rows of one solve, in the order an iteration takes them. Every body and contact a row names is in
/// range.
pub struct Solve<'a> {
    pub bodies: &'a mut [SolverBody],
    pub joints: &'a mut [SolverRow],
    pub contacts: &'a mut [SolverRow],
    pub frictions: &'a mut [SolverRow],
}

impl SolveCall {
    /// # Safety
    /// `function` is the solver's own function, and these are the arguments the game calls it with.
    pub unsafe fn run(&self, function: IterationsFn) -> f32 {
        // SAFETY: the caller's contract.
        unsafe {
            function(
                self.solver,
                self.objects,
                self.object_count,
                self.manifolds,
                self.manifold_count,
                self.joints,
                self.joint_count,
                self.info,
                self.drawer,
            )
        }
    }

    /// Runs the game's split-impulse solve of the penetrations, which comes before the iterations.
    ///
    /// # Safety
    /// As for `iterate`.
    pub unsafe fn split_impulse(&self) {
        // SAFETY: the caller's contract. The slot holds this function.
        unsafe {
            let function = (*self.solver).vtable.add(SPLIT_IMPULSE_SLOT).read();
            self.run(std::mem::transmute::<usize, IterationsFn>(function));
        }
    }

    /// Runs the game's own iteration `turn` through the vtable, as the game calls it. Returns the residual and stores
    /// it in the solver.
    ///
    /// # Safety
    /// The solver is live, set up for these arguments, and used by this thread alone.
    pub unsafe fn iterate(&self, turn: i32) -> f32 {
        // SAFETY: the caller's contract. The slot holds this function.
        unsafe {
            let function = (*self.solver).vtable.add(ITERATION_SLOT).read();
            let residual = std::mem::transmute::<usize, IterationFn>(function)(
                self.solver,
                turn,
                self.objects,
                self.object_count,
                self.manifolds,
                self.manifold_count,
                self.joints,
                self.joint_count,
                self.info,
                self.drawer,
            );
            (*self.solver).residual = residual;
            residual
        }
    }

    /// # Safety
    /// As for `iterate`.
    pub unsafe fn turns(&self) -> Turns {
        // SAFETY: the caller's contract.
        let (solver, info) = unsafe { (&*self.solver, &*self.info) };
        Turns {
            all: solver.most_iterations.max(info.iterations),
            contacts: info.iterations,
            enough: info.enough,
        }
    }

    /// Whether an iteration does nothing but solve the rows of the joints, contacts and frictions, each in the order of
    /// its array and through the given row functions.
    ///
    /// # Safety
    /// As for `iterate`, and the joints are live.
    pub unsafe fn is_plain(&self, both_limits: usize, lower_limit: usize) -> bool {
        // SAFETY: the caller's contract.
        let (solver, info) = unsafe { (&*self.solver, &*self.info) };
        // The game's iteration reads no other mode bit in this case, not even 0x100, the one for SIMD rows.
        info.mode & (RANDOM_ORDER | FRICTION_BETWEEN) == 0
            && solver.rolling.size == 0
            && (solver.both_limits, solver.lower_limit) == (both_limits, lower_limit)
            && (0..self.joint_count.max(0) as usize)
                .all(|at| {
                    // SAFETY: the caller's contract. There are `joint_count` joints.
                    unsafe { solves_in_rows_alone(*self.joints.add(at)) }
                })
            // SAFETY: as above.
            && unsafe {
                in_order(&solver.joint_order, solver.joints.size)
                    && in_order(&solver.contact_order, solver.contacts.size)
                    && in_order(&solver.friction_order, solver.frictions.size)
            }
    }

    /// The solve's bodies and rows, or `None` if a row names a body or contact that does not exist, or the same body
    /// twice.
    ///
    /// # Safety
    /// As for `iterate`, and nothing else reads or writes the solver's arrays while they are borrowed.
    pub unsafe fn solve<'a>(&self) -> Option<Solve<'a>> {
        // SAFETY: the caller's contract. The arrays do not overlap.
        let solve = unsafe {
            let solver = &*self.solver;
            Solve {
                bodies: array(&solver.bodies)?,
                joints: array(&solver.joints)?,
                contacts: array(&solver.contacts)?,
                frictions: array(&solver.frictions)?,
            }
        };
        let (bodies, contacts) = (solve.bodies.len(), solve.contacts.len());
        let holds = |at: i32, len: usize| usize::try_from(at).is_ok_and(|at| at < len);
        let rows = [&*solve.joints, &*solve.contacts, &*solve.frictions];
        let named = rows.into_iter().flatten().all(|row| {
            row.body_a != row.body_b && holds(row.body_a, bodies) && holds(row.body_b, bodies)
        }) && solve
            .frictions
            .iter()
            .all(|row| holds(row.contact, contacts));
        named.then_some(solve)
    }

    /// Stores the last iteration's residual in the solver, as the game does.
    ///
    /// # Safety
    /// As for `iterate`.
    pub unsafe fn leave(&self, residual: f32) {
        // SAFETY: the caller's contract.
        unsafe { (*self.solver).residual = residual };
    }
}

// Whether an iteration does no work for the joint outside of its rows: the joint is disabled, or its
// `solveConstraintObsolete` is a bare return, as it is for every joint in the game.
//
// # Safety
// `joint` is a live btTypedConstraint.
unsafe fn solves_in_rows_alone(joint: *const c_void) -> bool {
    const ENABLED: usize = 0x1c;
    const RETURNS: [u8; 2] = [0xc2, 0xc3];
    // SAFETY: the caller's contract. The vtable is the object's first field, and its slots hold code addresses.
    unsafe {
        if *joint.cast::<u8>().add(ENABLED) == 0 {
            return true;
        }
        let vtable = *joint.cast::<*const usize>();
        RETURNS.contains(&*(vtable.add(OBSOLETE_SOLVE_SLOT).read() as *const u8))
    }
}

// Whether the first `rows` entries of an order array are 0, 1, 2 and so on.
//
// # Safety
// `order` is a live array.
unsafe fn in_order(order: &AlignedArray<i32>, rows: i32) -> bool {
    // SAFETY: the caller's contract. The slice is dropped before anything writes the array.
    let order: Option<&mut [i32]> = unsafe { array(order) };
    let rows = usize::try_from(rows).unwrap_or(usize::MAX);
    order
        .and_then(|order| order.get(..rows))
        .is_some_and(|order| (0..).zip(order).all(|(at, &row)| at == row))
}

// # Safety
// `array` is live, and nothing else reads or writes its values while the slice is used.
unsafe fn array<'a, T>(array: &AlignedArray<T>) -> Option<&'a mut [T]> {
    let size = usize::try_from(array.size).ok()?;
    if size == 0 {
        return Some(&mut []);
    }
    let usable = !array.data.is_null() && array.data.is_aligned();
    // SAFETY: the caller's contract. The array holds `size` values.
    usable.then(|| unsafe { slice::from_raw_parts_mut(array.data, size) })
}

#[cfg(test)]
pub mod test_solver;
