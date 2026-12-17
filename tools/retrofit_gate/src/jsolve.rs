//! Gate: the J-form solve over captured problems gives answers whose hash equals the reference solver's, which
//! makes the two identical bit for bit. The reference hash was taken with its own diagonal constant while Retrofit
//! solves with the game's, so the gate passes only when both constants give that hash.

use std::path::PathBuf;

use anyhow::Context;
use retrofit_mlcp::{Avx2Fma, GAME_CFM, JForm, Problem};

use crate::jpath::{self, AnswerHash, JRunner, REFERENCE_CFM};

// Hashes the answers to every problem solved with `cfm`, and prints it with the failure and iteration counts.
fn answers_hash(cpu: Avx2Fma, views: &[(JForm<'_>, Problem<'_>)], name: &str, cfm: f32) -> u64 {
    let mut runner = JRunner::new(cpu, views);
    let (mut hash, mut failures, mut iterations) = (AnswerHash::default(), 0usize, 0u64);
    for (form, problem) in views {
        let (ok, answer) = runner.solve(*form, problem, cfm);
        hash.add(answer);
        failures += usize::from(!ok);
        iterations += u64::from(runner.iterations());
    }
    println!(
        "jsolve: {name} {:#010x}: answers hash {:016x}, failures {failures}, iterations {iterations}",
        cfm.to_bits(),
        hash.value()
    );
    hash.value()
}

pub fn run(expected: u64, paths: &[PathBuf]) -> anyhow::Result<bool> {
    let cpu = Avx2Fma::detect().context("this CPU lacks AVX2 or FMA")?;
    let records = jpath::load(paths)?;
    let views = jpath::views(&records)?;
    let reference = answers_hash(cpu, &views, "reference c", REFERENCE_CFM);
    let game = answers_hash(cpu, &views, "game c", GAME_CFM);
    let verdict = |hash: u64| {
        if hash == expected {
            "equals"
        } else {
            "DIFFERS from"
        }
    };
    println!(
        "jsolve: reference-c hash {reference:016x} {} the expected {expected:016x}; game-c hash {game:016x} {} it",
        verdict(reference),
        verdict(game)
    );
    Ok(reference == expected && game == expected)
}

#[cfg(test)]
mod tests {
    use retrofit_mlcp::{BodySolver, Dense, Solver};

    use super::*;

    fn hash(answer: &[f32]) -> u64 {
        let mut hash = AnswerHash::default();
        hash.add(answer);
        hash.value()
    }

    /// Pins the answer bits of one captured problem along the three paths the game's calls take. A changed value here
    /// means a changed solver: re-run the `jsolve` and `dense` gates against the captures and `tolerance` against the
    /// game's own answers before accepting it.
    #[test]
    fn a_captured_problems_answers_keep_their_bits() {
        let cpu = Avx2Fma::detect().expect("AVX2 and FMA");
        let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/jform-n538.bin");
        let records = jpath::load(&[fixture.into()]).unwrap();
        let views = jpath::views(&records).unwrap();
        let (form, problem) = &views[0];
        let mut answer = vec![0.0; problem.n()];

        let mut matrix = Dense::new(cpu, problem.n(), &records[0].a).unwrap();
        Solver::new(cpu)
            .solve(&mut matrix, problem, &mut answer)
            .unwrap();
        let by_matrix = hash(&answer);
        let mut runner = JRunner::new(cpu, &views);
        let (solved, by_j) = runner.solve(*form, problem, GAME_CFM);
        assert!(solved);
        let by_j = hash(by_j);
        BodySolver::new(cpu)
            .solve(form, problem, GAME_CFM, &mut answer)
            .unwrap();
        assert_eq!(
            [by_matrix, by_j, hash(&answer)],
            [
                0x1fa7_9830_318d_3b0d,
                0x1fa7_9830_318d_3b0d,
                0xf017_66be_f4a8_73a1
            ]
        );
    }
}
