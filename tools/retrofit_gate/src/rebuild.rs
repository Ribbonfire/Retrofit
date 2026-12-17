//! Gate: A rebuilt from each captured J-form equals the game's own A, every element bit for bit.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use retrofit_mlcp::{GAME_CFM, JScratch};

use crate::jform::{JRecord, JformReader};

pub fn run(paths: &[PathBuf]) -> anyhow::Result<bool> {
    let mut scratch = JScratch::default();
    let mut a = Vec::new();
    let (mut total, mut equal) = (0usize, 0usize);
    let mut first_difference = None;
    for path in paths {
        let (mut file_total, mut file_equal) = (0usize, 0usize);
        for record in JformReader::open(path)? {
            let record = record?;
            file_total += 1;
            match difference(&record, &mut scratch, &mut a)
                .with_context(|| format!("{}: record {}", path.display(), record.sequence))?
            {
                None => file_equal += 1,
                Some(at) if first_difference.is_none() => {
                    first_difference = Some(describe(path, &record, &a, at));
                }
                Some(_) => {}
            }
        }
        if file_total == 0 {
            bail!("{}: no records", path.display());
        }
        println!(
            "rebuild: {}: {file_equal}/{file_total} problems bit-equal to the game's A",
            path.display()
        );
        total += file_total;
        equal += file_equal;
    }
    println!("rebuild: {equal}/{total} problems bit-equal");
    if let Some(difference) = first_difference {
        println!("rebuild: first difference: {difference}");
    }
    Ok(equal == total)
}

/// Rebuilds the record's A into `a` and returns the index of the first element that differs from the game's,
/// or None when every element is bit-equal.
fn difference(
    record: &JRecord,
    scratch: &mut JScratch,
    a: &mut Vec<f32>,
) -> anyhow::Result<Option<usize>> {
    let form = record.form()?;
    a.resize(record.n * record.n, 0.0);
    scratch.rebuild_dense(&form, GAME_CFM, a)?;
    Ok(a.iter()
        .zip(&record.a)
        .position(|(ours, game)| ours.to_bits() != game.to_bits()))
}

fn describe(path: &Path, record: &JRecord, a: &[f32], at: usize) -> String {
    let (row, col) = (at / record.n, at % record.n);
    format!(
        "{} record {} (n {}): A[{row}][{col}] ours {:#010x} game {:#010x}",
        path.display(),
        record.sequence,
        record.n,
        a[at].to_bits(),
        record.a[at].to_bits()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One captured problem (n = 538, sequence 47), so `cargo test` checks the formation against the game itself
    /// rather than against this crate's own reading of it.
    const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/jform-n538.bin");

    #[test]
    fn a_captured_problem_rebuilds_bit_equal_to_the_games_a() {
        let mut records = JformReader::open(Path::new(FIXTURE)).unwrap();
        let record = records.next().unwrap().unwrap();
        assert!(records.next().is_none());
        assert_eq!((record.sequence, record.n), (47, 538));
        let mut a = Vec::new();
        let at = difference(&record, &mut JScratch::default(), &mut a).unwrap();
        assert_eq!(
            at,
            None,
            "{}",
            at.map_or(String::new(), |at| describe(
                Path::new(FIXTURE),
                &record,
                &a,
                at
            ))
        );
    }

    #[test]
    fn one_flipped_bit_in_the_games_a_is_found() {
        let mut record = JformReader::open(Path::new(FIXTURE))
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        let at = 5 * record.n + 3;
        record.a[at] = f32::from_bits(record.a[at].to_bits() ^ 1);
        let found = difference(&record, &mut JScratch::default(), &mut Vec::new()).unwrap();
        assert_eq!(found, Some(at));
    }
}
