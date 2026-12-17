//! Measures the J solve's time per problem under the same protocol as the reference implementation's profiler,
//! so the two can be run alternately on the same captures and compared.
//!
//! One thread pinned to logical processor 2, the reference diagonal constant, 7 rounds over every problem. Each
//! solve is timed on the wall clock, including the J-form matrix set-up; the result is the median over rounds of
//! each round's median. The answers' hash is printed as well: if it equals the reference's, both did the same work.

use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, bail};
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadAffinityMask};

use crate::jpath::{self, AnswerHash, JRunner, REFERENCE_CFM};

const ROUNDS: usize = 7;
// Logical processor 2 (core 1's first thread), away from processor 0's interrupt load. The reference profiler pins
// the same one.
const PIN_MASK: usize = 1 << 2;

fn pin() -> anyhow::Result<()> {
    // SAFETY: GetCurrentThread returns a pseudo-handle that is always valid for the calling thread, and the mask
    // selects a single logical processor. The call has no other preconditions.
    let previous = unsafe { SetThreadAffinityMask(GetCurrentThread(), PIN_MASK) };
    if previous == 0 {
        bail!("cannot pin this thread to processor mask {PIN_MASK:#x}");
    }
    Ok(())
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

pub fn run(paths: &[PathBuf]) -> anyhow::Result<bool> {
    let cpu = retrofit_mlcp::Avx2Fma::detect().context("this CPU lacks AVX2 or FMA")?;
    let records = jpath::load(paths)?;
    let views = jpath::views(&records)?;
    pin()?;
    let mut runner = JRunner::new(cpu, &views);
    let (mut hash, mut failures, mut iterations) = (AnswerHash::default(), 0usize, 0u64);
    let mut per_round = Vec::with_capacity(ROUNDS);
    let mut times = Vec::with_capacity(views.len());
    for round in 0..ROUNDS {
        times.clear();
        for (form, problem) in &views {
            let started = Instant::now();
            let (ok, answer) = runner.solve(*form, problem, REFERENCE_CFM);
            times.push(started.elapsed().as_secs_f64() * 1e6);
            if round == 0 {
                hash.add(answer);
                failures += usize::from(!ok);
                iterations += u64::from(runner.iterations());
            }
        }
        per_round.push(median(&mut times));
        println!(
            "round {round}: median {:.1} us per problem",
            per_round[round]
        );
    }
    println!(
        "answers hash {:016x}, failures {failures}, iterations {iterations}",
        hash.value()
    );
    let (fastest, slowest) = per_round
        .iter()
        .fold((f64::INFINITY, 0.0f64), |(lo, hi), &t| {
            (lo.min(t), hi.max(t))
        });
    println!(
        "median per problem {:.1} us (rounds {fastest:.1}-{slowest:.1})",
        median(&mut per_round)
    );
    Ok(true)
}
