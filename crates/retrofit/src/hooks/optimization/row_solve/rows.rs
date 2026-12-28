//! The rows of one solve in a faster layout, and the iterations over them.
//!
//! The game's row function multiplies, adds and stores for every row, although in a resting creation half of the rows
//! change nothing: a contact that no longer pushes, or a friction already at its limit. The next row on the same body
//! has to wait for those stores. Here a row that changes nothing writes nothing, so the processor can run ahead into
//! the rows after it.
//!
//! The arithmetic is the game's, in its order: every product, sum and fused operation behind a row's change is rounded
//! as in the game's two functions. Two differences remain. The sign of a zero can differ where the game adds a zero to
//! a negative zero. And where a row changes nothing but its direction is NaN, the game spoils the body's velocity and
//! this code leaves it alone.

use std::arch::x86_64::*;

use retrofit_mlcp::Avx2Fma;

use crate::game::bullet::row_solver::{Solve, SolverBody, SolverRow, Turns};

/// A row, with its fields in the order they are read. Each `[f32; 8]` is a linear half and an angular half, like a
/// body's velocity.
#[repr(C, align(32))]
#[derive(Clone, Copy)]
struct Row {
    /// The directions along which each body's velocity is measured.
    along_a: [f32; 8],
    along_b: [f32; 8],
    /// The velocity change a unit impulse gives each body.
    gives_a: [f32; 8],
    gives_b: [f32; 8],
    a: u32,
    b: u32,
    rhs: f32,
    cfm: f32,
    inverse_diagonal: f32,
    low: f32,
    high: f32,
    impulse: f32,
}

/// A body's velocity change, linear then angular.
#[repr(C, align(32))]
#[derive(Clone, Copy)]
struct Change([f32; 8]);

/// A friction row's contact, and the friction coefficient that turns the contact's impulse into the row's limits.
#[derive(Clone, Copy)]
struct Grip {
    contact: u32,
    friction: f32,
}

/// One solve. The buffers grow to the largest solve the thread has seen; after that `load` allocates nothing.
#[derive(Default)]
pub struct Rows {
    changes: Vec<Change>,
    joints: Vec<Row>,
    /// The number of iterations that solve each joint row.
    joint_turns: Vec<i32>,
    contacts: Vec<Row>,
    frictions: Vec<Row>,
    grips: Vec<Grip>,
}

fn joined(first: [f32; 4], second: [f32; 4]) -> [f32; 8] {
    std::array::from_fn(|at| if at < 4 { first[at] } else { second[at - 4] })
}

fn times(left: [f32; 4], right: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|at| left[at] * right[at])
}

impl Row {
    /// The row's body indices must be in range of `bodies`, which `Solve` guarantees.
    fn of(row: &SolverRow, bodies: &[SolverBody]) -> Self {
        let (a, b) = (row.body_a as u32, row.body_b as u32);
        let gives = |normal, turn, body: u32| {
            joined(times(normal, bodies[body as usize].inverse_mass), turn)
        };
        Self {
            along_a: joined(row.normal_a, row.angular_a),
            along_b: joined(row.normal_b, row.angular_b),
            gives_a: gives(row.normal_a, row.turn_a, a),
            gives_b: gives(row.normal_b, row.turn_b, b),
            a,
            b,
            rhs: row.rhs,
            cfm: row.cfm,
            inverse_diagonal: row.inverse_diagonal,
            low: row.low,
            high: row.high,
            impulse: row.impulse[0],
        }
    }
}

/// The largest squared residual so far. A NaN is ignored, as in the game.
struct Worst(f32);

impl Worst {
    #[inline]
    fn see(&mut self, residual: f32) {
        let squared = residual * residual;
        if squared > self.0 {
            self.0 = squared;
        }
    }
}

impl Rows {
    pub fn load(&mut self, solve: &Solve) {
        let bodies = &*solve.bodies;
        let fill = |rows: &mut Vec<Row>, from: &[SolverRow]| {
            rows.clear();
            rows.extend(from.iter().map(|row| Row::of(row, bodies)));
        };
        fill(&mut self.joints, solve.joints);
        fill(&mut self.contacts, solve.contacts);
        fill(&mut self.frictions, solve.frictions);
        self.changes.clear();
        self.changes
            .extend(bodies.iter().map(|body| Change(body.change)));
        self.joint_turns.clear();
        self.joint_turns
            .extend(solve.joints.iter().map(|row| row.iterations));
        self.grips.clear();
        self.grips.extend(solve.frictions.iter().map(|row| Grip {
            contact: row.contact as u32,
            friction: row.friction,
        }));
    }

    /// Runs the iterations from `first` on and returns the last one's residual.
    pub fn run(&mut self, _cpu: Avx2Fma, first: i32, turns: &Turns) -> f32 {
        // SAFETY: `_cpu` proves the features. `load` took every row from a `Solve`, whose rows name only its own bodies
        // and contacts, and loaded all of those.
        unsafe { self.iterate(first, turns) }
    }

    // # Safety
    // Every row's bodies are in `changes`, and every grip's contact is in `contacts`.
    #[target_feature(enable = "avx2,fma")]
    unsafe fn iterate(&mut self, first: i32, turns: &Turns) -> f32 {
        let changes = self.changes.as_mut_ptr();
        let mut residual = 0.0;
        for turn in first..turns.all {
            let mut worst = Worst(0.0);
            for (row, &turns) in self.joints.iter_mut().zip(&self.joint_turns) {
                if turn < turns {
                    // SAFETY: the caller's contract.
                    unsafe { solve::<false>(changes, row, &mut worst) };
                }
            }
            if turn < turns.contacts {
                for row in &mut self.contacts {
                    // SAFETY: the caller's contract.
                    unsafe { solve::<true>(changes, row, &mut worst) };
                }
                for (row, grip) in self.frictions.iter_mut().zip(&self.grips) {
                    // SAFETY: the caller's contract.
                    let pushed =
                        unsafe { self.contacts.get_unchecked(grip.contact as usize) }.impulse;
                    if pushed > 0.0 {
                        row.high = pushed * grip.friction;
                        row.low = -row.high;
                        // SAFETY: the caller's contract.
                        unsafe { solve::<false>(changes, row, &mut worst) };
                    }
                }
            }
            residual = worst.0;
            if turns.end_at(residual) {
                break;
            }
        }
        // The game's code that runs next is built for SSE.
        _mm256_zeroupper();
        residual
    }

    /// Writes what the iterations changed back to the solve this was loaded from.
    pub fn store(&self, solve: &mut Solve) {
        for (body, change) in solve.bodies.iter_mut().zip(&self.changes) {
            body.change = change.0;
        }
        for (rows, ours) in [
            (&mut *solve.joints, &self.joints),
            (&mut *solve.contacts, &self.contacts),
            (&mut *solve.frictions, &self.frictions),
        ] {
            for (row, ours) in rows.iter_mut().zip(ours) {
                row.impulse = [ours.impulse; 4];
                (row.low, row.high) = (ours.low, ours.high);
            }
        }
    }

    /// Whether `solve` holds what `store` would write, ignoring the sign of zeros.
    pub fn equal(&self, solve: &Solve) -> bool {
        let same = |a: f32, b: f32| a == b || (a.is_nan() && b.is_nan());
        let rows = [
            (&*solve.joints, &self.joints),
            (&*solve.contacts, &self.contacts),
            (&*solve.frictions, &self.frictions),
        ];
        solve
            .bodies
            .iter()
            .zip(&self.changes)
            .all(|(body, ours)| body.change.iter().zip(&ours.0).all(|(&a, &b)| same(a, b)))
            && rows.into_iter().all(|(rows, ours)| {
                rows.iter().zip(ours).all(|(row, ours)| {
                    same(row.impulse[0], ours.impulse)
                        && same(row.low, ours.low)
                        && same(row.high, ours.high)
                })
            })
    }
}

/// Solves one row: applies the impulse that brings the bodies' velocity along it to its target, within the row's
/// limits. `LOWER` drops the upper limit, as the game's function for contacts does.
///
/// # Safety
/// `changes` holds both of the row's bodies, and nothing else borrows them.
#[inline]
#[target_feature(enable = "avx2,fma")]
#[expect(
    clippy::neg_cmp_op_on_partial_ord,
    reason = "a sum that is not a number falls to the limit, as the game's masks have it"
)]
unsafe fn solve<const LOWER: bool>(changes: *mut Change, row: &mut Row, worst: &mut Worst) {
    // SAFETY: the caller's contract. The `[f32; 8]` fields of `Change` and `Row` are 32-byte aligned.
    unsafe {
        let a = changes.add(row.a as usize).cast::<f32>();
        let b = changes.add(row.b as usize).cast::<f32>();
        // The game's `dpps` sums a vector's products as (x + y) + z. The two 128-bit halves are the linear and the
        // angular part, and the two bodies are done side by side.
        let of_a = _mm256_mul_ps(_mm256_load_ps(row.along_a.as_ptr()), _mm256_load_ps(a));
        let of_b = _mm256_mul_ps(_mm256_load_ps(row.along_b.as_ptr()), _mm256_load_ps(b));
        let xy = _mm256_unpacklo_ps(of_a, of_b);
        let sum = _mm256_add_ps(xy, _mm256_permute_ps::<0b1110>(xy));
        let sum = _mm256_add_ps(sum, _mm256_unpackhi_ps(of_a, of_b));
        let speeds = _mm_add_ps(_mm256_castps256_ps128(sum), _mm256_extractf128_ps::<1>(sum));
        let diagonal = _mm_set_ss(row.inverse_diagonal);
        let start = _mm_set_ss(row.rhs - row.cfm * row.impulse);
        let less_a = _mm_fnmadd_ss(speeds, diagonal, start);
        let less_both = _mm_fnmadd_ss(_mm_movehdup_ps(speeds), diagonal, less_a);
        let mut change = _mm_cvtss_f32(less_both);
        let mut impulse = row.impulse + change;
        if !(row.low < impulse) {
            impulse = row.low;
            change = row.low - row.impulse;
        } else if !LOWER && !(impulse < row.high) {
            impulse = row.high;
            change = row.high - row.impulse;
        }
        row.impulse = impulse;
        // The game applies the zero change too, which only shows when the row's direction is NaN.
        if change == 0.0 {
            return;
        }
        let by = _mm256_set1_ps(change);
        for (body, gives) in [(a, &row.gives_a), (b, &row.gives_b)] {
            let gives = _mm256_load_ps(gives.as_ptr());
            _mm256_store_ps(body, _mm256_fmadd_ps(gives, by, _mm256_load_ps(body)));
        }
        worst.see(change / row.inverse_diagonal);
    }
}
