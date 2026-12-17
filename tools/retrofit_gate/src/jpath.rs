//! The J-form solve over captured problems, run exactly as the reference implementation runs it so that answers
//! and times compare one to one.

use std::path::PathBuf;

use retrofit_mlcp::{Avx2Fma, JForm, JScratch, Problem, Solver};

use crate::jform::{self, JRecord};

/// The diagonal constant the reference J-path hash was taken with: 0x39d1b715, the lowest f32 that fits every
/// captured diagonal. Retrofit itself uses the game's division, `GAME_CFM` (0x39d1b717). Every value between the
/// two gives the same A. The J path adds the constant in f64, where they could diverge, yet on the 192 captured
/// problems both give the same answers, and `jsolve` passes only while they do.
pub const REFERENCE_CFM: f32 = f32::from_bits(0x39d1_b715);

/// All records of all files: the files in the order given, each file's records in sequence order.
pub fn load(paths: &[PathBuf]) -> anyhow::Result<Vec<JRecord>> {
    let mut records = Vec::new();
    for path in paths {
        records.extend(jform::read_sorted(path)?);
    }
    let (n_min, n_max) = records
        .iter()
        .fold((usize::MAX, 0), |(lo, hi), r| (lo.min(r.n), hi.max(r.n)));
    println!("{} problems, n {n_min}..{n_max}", records.len());
    Ok(records)
}

/// Each record's validated J-form and problem, built once so a timed solve does no validation.
pub fn views(records: &[JRecord]) -> anyhow::Result<Vec<(JForm<'_>, Problem<'_>)>> {
    records
        .iter()
        .map(|record| {
            let views = (record.form()?, record.problem()?);
            anyhow::Ok(views)
        })
        .collect()
}

/// FNV-1a 64 over the answers' f32 bits, little-endian, in solve order. The reference solver hashes the same way.
pub struct AnswerHash(u64);

impl Default for AnswerHash {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl AnswerHash {
    pub fn add(&mut self, answer: &[f32]) {
        for value in answer {
            for byte in value.to_bits().to_le_bytes() {
                self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        }
    }

    pub fn value(&self) -> u64 {
        self.0
    }
}

/// The solver, its J-form buffers and one answer buffer, all reused across problems as the reference run reuses
/// them. A failed solve leaves the buffer untouched, so the hash picks up the previous problem's answers there,
/// exactly as the reference hash does.
pub struct JRunner {
    solver: Solver,
    scratch: JScratch,
    answer: Vec<f32>,
}

impl JRunner {
    pub fn new(cpu: Avx2Fma, views: &[(JForm, Problem)]) -> Self {
        let n_max = views.iter().map(|(_, problem)| problem.n()).max();
        Self {
            solver: Solver::new(cpu),
            scratch: JScratch::default(),
            answer: vec![0.0; n_max.unwrap_or(0)],
        }
    }

    /// Solves one problem with diagonal constant `cfm`. Returns whether it succeeded, and the n-value answer slot.
    pub fn solve(&mut self, form: JForm, problem: &Problem, cfm: f32) -> (bool, &[f32]) {
        let mut matrix = self.scratch.matrix(form, cfm);
        let answer = &mut self.answer[..problem.n()];
        let ok = self.solver.solve(&mut matrix, problem, answer).is_ok();
        (ok, answer)
    }

    pub fn iterations(&self) -> u32 {
        self.solver.iterations()
    }
}
