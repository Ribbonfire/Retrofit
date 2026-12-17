//! J-form calls made of contacts between bodies, for the tests of the J-form path's levers.

use retrofit_mlcp::{Block, JForm, JROW, Problem};

use super::JProblem;

/// Three-row contacts between body pairs: a normal row and two friction rows bound to it.
pub(super) struct Contacts {
    pub n: usize,
    pub j: Vec<f32>,
    pub jinvm: Vec<f32>,
    pub blocks: Vec<Block>,
    pub bodies: usize,
    pub b: Vec<f32>,
    pub lo: Vec<f32>,
    pub hi: Vec<f32>,
    pub dep: Vec<i32>,
}

impl Contacts {
    pub fn new(pairs: &[(i32, i32)], bodies: usize) -> Self {
        let n = 3 * pairs.len();
        let (mut j, mut jinvm) = (vec![0.0; 2 * n * JROW], vec![0.0; 2 * n * JROW]);
        let mut blocks = Vec::new();
        for (c, &(body_a, body_b)) in pairs.iter().enumerate() {
            let row = 3 * c;
            blocks.push(Block {
                row: row as u32,
                rows: 3,
                body_a,
                body_b,
            });
            for (side, body) in [body_a, body_b].into_iter().enumerate() {
                let inverse_mass = 0.5 + body as f32 * 0.25;
                for r in 0..3 {
                    let at = (2 * row + side * 3 + r) * JROW;
                    for lane in [0, 1, 2, 4, 5, 6] {
                        let value =
                            ((c * 13 + side * 7 + r * 5 + lane * 3) % 17) as f32 / 8.0 - 1.0;
                        j[at + lane] = value;
                        jinvm[at + lane] = value * inverse_mass;
                    }
                }
            }
        }
        Self {
            n,
            j,
            jinvm,
            blocks,
            bodies,
            b: (0..n).map(|i| ((i * 7 % 5) as f32 - 2.0) * 0.4).collect(),
            lo: (0..n)
                .map(|i| if i % 3 == 0 { 0.0 } else { -0.5 })
                .collect(),
            hi: (0..n)
                .map(|i| if i % 3 == 0 { f32::MAX } else { 0.5 })
                .collect(),
            dep: (0..n)
                .map(|i| if i % 3 == 0 { -1 } else { (i - i % 3) as i32 })
                .collect(),
        }
    }

    pub fn form(&self) -> JForm<'_> {
        JForm::new(self.n, &self.j, &self.jinvm, &self.blocks, self.bodies).expect("a valid J-form")
    }

    pub fn problem(&self) -> Problem<'_> {
        Problem::new(&self.b, &self.lo, &self.hi, &self.dep).expect("valid vectors")
    }

    /// Runs `f` on this call's J-form problem.
    pub fn with_call<R>(&self, cfm: f32, f: impl FnOnce(JProblem<'_>) -> R) -> R {
        let (form, problem) = (self.form(), self.problem());
        f(JProblem {
            form: &form,
            cfm,
            problem: &problem,
        })
    }
}

pub(super) fn bits(values: &[f32]) -> Vec<u32> {
    values.iter().map(|value| value.to_bits()).collect()
}
