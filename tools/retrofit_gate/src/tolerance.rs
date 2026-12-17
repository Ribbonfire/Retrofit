//! Gate: on every problem the game's own solver answered, the dense answer agrees with the game's by the
//! [`Agreement`] criterion.

use std::path::PathBuf;

use anyhow::Context;
use retrofit_mlcp::{Agreement, Avx2Fma, Dense, Solver};

use crate::capture::{self, CRecord};

// Solves one captured problem densely with a fresh solver and judges the answer against the game's; None when
// the solve failed.
fn judge(cpu: Avx2Fma, record: &CRecord) -> anyhow::Result<Option<Agreement>> {
    let problem = record.problem()?;
    let mut matrix = Dense::new(cpu, record.n, &record.a)?;
    let mut solver = Solver::new(cpu);
    let mut ours = vec![0.0; record.n];
    if solver.solve(&mut matrix, &problem, &mut ours).is_err() {
        return Ok(None);
    }
    let (lo, hi) = solver.stage2_bounds();
    Ok(Some(Agreement::measure(
        &record.b,
        &ours,
        &record.x_after,
        lo,
        hi,
    )))
}

pub fn run(dirs: &[PathBuf]) -> anyhow::Result<bool> {
    let cpu = Avx2Fma::detect().context("this CPU lacks AVX2 or FMA")?;
    let (mut judged, mut matched, mut unsolved, mut skipped) = (0usize, 0usize, 0usize, 0usize);
    let mut worst = Agreement {
        rel: 0.0,
        rel_finite: 0.0,
        same_state: 1.0,
    };
    for dir in dirs {
        for record in capture::read_sorted(&dir.join("capture.bin"))? {
            if !record.ok {
                skipped += 1;
                continue;
            }
            judged += 1;
            let label = || format!("{} record {}", dir.display(), record.sequence);
            match judge(cpu, &record).with_context(label)? {
                None => {
                    unsolved += 1;
                    println!("tolerance: {}: our solve failed", label());
                }
                Some(agreement) => {
                    worst.rel = worst.rel.max(agreement.rel);
                    worst.rel_finite = worst.rel_finite.max(agreement.rel_finite);
                    worst.same_state = worst.same_state.min(agreement.same_state);
                    if agreement.matches() {
                        matched += 1;
                    } else {
                        println!("tolerance: {}: {agreement:?}", label());
                    }
                }
            }
        }
    }
    println!(
        "tolerance: {matched}/{judged} game-ok problems agree ({unsolved} unsolved by ours, {skipped} the game \
         failed skipped); worst rel {:.3e}, rel over finite b {:.3e}, same state {:.4}",
        worst.rel, worst.rel_finite, worst.same_state
    );
    Ok(judged > 0 && matched == judged)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use retrofit_mlcp::{GAME_CFM, JScratch};

    use super::*;
    use crate::jform::JformReader;

    // The J path (elements computed on demand, diagonal constant added in f64) and the dense path (the game's own
    // f32 A) do different arithmetic, so their answers need not be bit-equal. They must still agree by the
    // criterion the game's answers are held to.
    #[test]
    fn the_j_path_and_the_dense_path_agree_on_a_captured_problem() {
        let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/jform-n538.bin");
        let record = JformReader::open(Path::new(fixture))
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        let cpu = Avx2Fma::detect().expect("the test machine has AVX2 and FMA");
        let problem = record.problem().unwrap();

        let mut dense_solver = Solver::new(cpu);
        let mut dense = vec![0.0; record.n];
        let mut matrix = Dense::new(cpu, record.n, &record.a).unwrap();
        dense_solver
            .solve(&mut matrix, &problem, &mut dense)
            .unwrap();

        let mut scratch = JScratch::default();
        let mut j_matrix = scratch.matrix(record.form().unwrap(), GAME_CFM);
        let mut j = vec![0.0; record.n];
        Solver::new(cpu)
            .solve(&mut j_matrix, &problem, &mut j)
            .unwrap();

        let (lo, hi) = dense_solver.stage2_bounds();
        let agreement = Agreement::measure(&record.b, &j, &dense, lo, hi);
        assert!(agreement.matches(), "{agreement:?}");
    }
}
