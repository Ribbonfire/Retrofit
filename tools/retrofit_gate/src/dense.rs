//! Gate: the dense solve's answers on captured problems are byte-equal to a baseline file from the reference solver.
//!
//! The file holds, per problem in input order, one byte (1: solved) and the n answers' f32 bits, little-endian.
//! An unsolved problem's answers are NaN, the value the reference solver's answer buffer starts with.

use std::path::{Path, PathBuf};

use anyhow::Context;
use retrofit_mlcp::{Avx2Fma, Dense, Problem, Solver};

use crate::{capture, jform};

// One solver reused for every problem, as the reference run does, and the answers written so far.
struct DenseRun {
    cpu: Avx2Fma,
    solver: Solver,
    expected: Vec<u8>,
    ours: Vec<u8>,
    first_difference: Option<String>,
    problems: usize,
    solved: usize,
}

impl DenseRun {
    fn add(&mut self, label: String, a: &[f32], problem: &Problem) -> anyhow::Result<()> {
        let mut matrix = Dense::new(self.cpu, problem.n(), a).with_context(|| label.clone())?;
        let mut answer = vec![f32::NAN; problem.n()];
        let ok = self.solver.solve(&mut matrix, problem, &mut answer).is_ok();
        let start = self.ours.len();
        self.ours.push(u8::from(ok));
        self.ours
            .extend(answer.iter().flat_map(|v| v.to_bits().to_le_bytes()));
        let written = &self.ours[start..];
        if self.first_difference.is_none()
            && self.expected.get(start..self.ours.len()) != Some(written)
        {
            self.first_difference = Some(format!("problem {} ({label})", self.problems));
        }
        self.problems += 1;
        self.solved += usize::from(ok);
        Ok(())
    }

    // A run folder's capture.bin, or a jform.bin (whose A is the game's own).
    fn add_input(&mut self, input: &Path) -> anyhow::Result<()> {
        let label = |sequence: u64| format!("{} record {sequence}", input.display());
        if input.is_dir() {
            for record in capture::read_sorted(&input.join("capture.bin"))? {
                self.add(label(record.sequence), &record.a, &record.problem()?)?;
            }
        } else {
            for record in jform::read_sorted(input)? {
                self.add(label(record.sequence), &record.a, &record.problem()?)?;
            }
        }
        Ok(())
    }
}

pub fn run(baseline: &Path, inputs: &[PathBuf]) -> anyhow::Result<bool> {
    let cpu = Avx2Fma::detect().context("this CPU lacks AVX2 or FMA")?;
    let expected =
        std::fs::read(baseline).with_context(|| format!("reading {}", baseline.display()))?;
    let mut run = DenseRun {
        cpu,
        solver: Solver::new(cpu),
        ours: Vec::with_capacity(expected.len()),
        expected,
        first_difference: None,
        problems: 0,
        solved: 0,
    };
    for input in inputs {
        run.add_input(input)?;
    }
    let equal = run.ours == run.expected;
    println!(
        "dense: {} problems, {} solved, {} bytes against the baseline's {}: {}",
        run.problems,
        run.solved,
        run.ours.len(),
        run.expected.len(),
        if equal { "byte-equal" } else { "DIFFERENT" }
    );
    if let Some(difference) = run.first_difference {
        println!("dense: first difference at {difference}");
    }
    Ok(equal)
}
