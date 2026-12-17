//! Reader for capture.bin: one record per solveMLCP call captured in the game, with the game's own answer.
//!
//! A record is a 40-byte header (b"VSRC", version 1, sequence u64, ..., n u32 at byte 28, and at byte 37 whether
//! the game's solver returned true), then A (n x n f32), b, lo, hi (n f32 each), the limit dependency (n i32),
//! and x before and after the call (n f32 each).

use std::io::BufRead;
use std::path::Path;

use anyhow::bail;
use retrofit_mlcp::Problem;

use crate::record_input::{RecordInput, header_word};

const MAGIC: [u8; 4] = *b"VSRC";
const VERSION: u32 = 1;
const HEADER_WORDS: u64 = 10;
const OK_BYTE: usize = 37;

pub struct CRecord {
    pub sequence: u64,
    pub n: usize,
    /// Whether the game's solver returned true.
    pub ok: bool,
    pub a: Vec<f32>,
    pub b: Vec<f32>,
    pub lo: Vec<f32>,
    pub hi: Vec<f32>,
    pub dep: Vec<i32>,
    /// The game's answer.
    pub x_after: Vec<f32>,
}

impl CRecord {
    pub fn problem(&self) -> anyhow::Result<Problem<'_>> {
        Ok(Problem::new(&self.b, &self.lo, &self.hi, &self.dep)?)
    }
}

/// All records of the file, sorted by sequence.
pub fn read_sorted(path: &Path) -> anyhow::Result<Vec<CRecord>> {
    let mut input = RecordInput::open(path)?;
    let mut records = Vec::new();
    while !input.at_end()? {
        records.push(record(&mut input)?);
    }
    if records.is_empty() {
        bail!("{}: no records", path.display());
    }
    records.sort_by_key(|record| record.sequence);
    Ok(records)
}

fn record<R: BufRead>(input: &mut RecordInput<R>) -> anyhow::Result<CRecord> {
    let start = input.offset();
    let header = input.take_words(HEADER_WORDS)?;
    let word = |at: usize| header_word(&header, at);
    if header[..4] != MAGIC || word(4) != VERSION {
        bail!(
            "{}: no VSRC v{VERSION} record at byte {start}",
            input.label()
        );
    }
    let sequence = u64::from(word(8)) | (u64::from(word(12)) << 32);
    let n = u64::from(word(28));
    let a = input.words(n * n, f32::from_le_bytes)?;
    let b = input.words(n, f32::from_le_bytes)?;
    let lo = input.words(n, f32::from_le_bytes)?;
    let hi = input.words(n, f32::from_le_bytes)?;
    let dep = input.words(n, i32::from_le_bytes)?;
    input.skip_words(n)?;
    let x_after = input.words(n, f32::from_le_bytes)?;
    Ok(CRecord {
        sequence,
        n: usize::try_from(n)?,
        ok: header[OK_BYTE] != 0,
        a,
        b,
        lo,
        hi,
        dep,
        x_after,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One record with n = 2 in which every float equals its index plus a per-field base, and the game returned `ok`.
    fn record_bytes(sequence: u64, ok: bool) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&sequence.to_le_bytes());
        out.extend_from_slice(&[0; 12]);
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&[0, 0, 0, 0, 0, u8::from(ok), 0, 0]);
        let floats =
            |count: usize, base: f32| (0..count).flat_map(move |i| (base + i as f32).to_le_bytes());
        out.extend(floats(4, 0.0));
        out.extend(floats(6, 100.0));
        out.extend([-1i32, 0].iter().flat_map(|d| d.to_le_bytes()));
        out.extend(floats(4, 200.0));
        out
    }

    #[test]
    fn a_record_is_read_whole() {
        let data = record_bytes(9, true);
        let mut input = RecordInput::new(&data[..], "test".into());
        let read = record(&mut input).unwrap();
        assert!(input.at_end().unwrap());
        assert_eq!((read.sequence, read.n, read.ok), (9, 2, true));
        assert_eq!(read.a, [0.0, 1.0, 2.0, 3.0]);
        assert_eq!((read.b[1], read.lo[0], read.hi[1]), (101.0, 102.0, 105.0));
        assert_eq!(read.dep, [-1, 0]);
        assert_eq!(read.x_after, [202.0, 203.0]);
        let refused = record_bytes(10, false);
        assert!(
            !record(&mut RecordInput::new(&refused[..], "test".into()))
                .unwrap()
                .ok
        );
    }

    #[test]
    fn a_cut_or_foreign_record_is_an_error() {
        let data = record_bytes(1, true);
        assert!(
            record(&mut RecordInput::new(
                &data[..data.len() - 1],
                "test".into()
            ))
            .is_err()
        );
        let mut foreign = data;
        foreign[3] = b'J';
        assert!(record(&mut RecordInput::new(&foreign[..], "test".into())).is_err());
    }
}
