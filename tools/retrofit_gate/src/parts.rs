//! Gate: a captured problem solved part by part gives the same answer as the whole problem, bit for bit.
//!
//! This holds offline on captured piles and on two separate builds in one call. The gate checks it for Retrofit's
//! own split; on the game's live calls the split agrees with the game's answers within rounding.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::Context;
use retrofit_mlcp::{Avx2Fma, GAME_CFM, Parts, Solver, Split};

use crate::jpath::{self, JRunner};

#[derive(Default)]
struct Tally {
    answered: usize,
    parts: usize,
    equal: usize,
    differ: usize,
    max_rel: f64,
    one_part: usize,
    crossing: usize,
    /// A part failed where the whole solved: the split would lose an answer.
    parts_failed: usize,
    /// The whole failed where the parts answered.
    whole_failed: usize,
    whole_time: Duration,
    split_time: Duration,
}

pub fn run(paths: &[PathBuf]) -> anyhow::Result<bool> {
    let cpu = Avx2Fma::detect().context("this CPU lacks AVX2 or FMA")?;
    let records = jpath::load(paths)?;
    let views = jpath::views(&records)?;
    let mut runner = JRunner::new(cpu, &views);
    let (mut solver, mut parts) = (Solver::new(cpu), Parts::default());
    let mut tally = Tally::default();
    for (record, (form, problem)) in records.iter().zip(&views) {
        let started = Instant::now();
        let (whole_ok, whole) = runner.solve(*form, problem, GAME_CFM);
        tally.whole_time += started.elapsed();
        let started = Instant::now();
        let split = parts.solve(&mut solver, form, GAME_CFM, problem);
        tally.split_time += started.elapsed();
        match split {
            Split::Answered { parts: count } => {
                tally.answered += 1;
                tally.parts += count;
                if !whole_ok {
                    tally.whole_failed += 1;
                    println!(
                        "parts: record {} (n {}, {count} parts): the whole failed, the parts answered",
                        record.sequence, record.n
                    );
                } else if whole
                    .iter()
                    .zip(parts.answer())
                    .all(|(a, b)| a.to_bits() == b.to_bits())
                {
                    tally.equal += 1;
                } else {
                    tally.differ += 1;
                    let rel = parts.relative_difference(whole);
                    tally.max_rel = tally.max_rel.max(rel);
                    println!(
                        "parts: record {} (n {}, {count} parts) DIFFERS from the whole, rel {rel:.3e}",
                        record.sequence, record.n
                    );
                }
            }
            Split::OnePart => tally.one_part += 1,
            Split::CrossingDependency => tally.crossing += 1,
            Split::Failed(error) => {
                if whole_ok {
                    tally.parts_failed += 1;
                    println!(
                        "parts: record {} (n {}): a part failed ({error}) where the whole solved",
                        record.sequence, record.n
                    );
                }
            }
        }
    }
    println!(
        "parts: {} problems; split {} into {} parts: equal {}, differ {} (max rel {:.3e}); one part {}, crossing \
         dependency {}; parts failed where the whole solved {}, the whole failed where the parts answered {}",
        records.len(),
        tally.answered,
        tally.parts,
        tally.equal,
        tally.differ,
        tally.max_rel,
        tally.one_part,
        tally.crossing,
        tally.parts_failed,
        tally.whole_failed
    );
    println!(
        "parts: one pass each, whole {:.1} ms, split {:.1} ms (x{:.2}; a debug build or a busy machine skews it)",
        tally.whole_time.as_secs_f64() * 1e3,
        tally.split_time.as_secs_f64() * 1e3,
        tally.whole_time.as_secs_f64() / tally.split_time.as_secs_f64().max(1e-9)
    );
    Ok(tally.answered > 0 && tally.differ == 0 && tally.parts_failed == 0)
}
