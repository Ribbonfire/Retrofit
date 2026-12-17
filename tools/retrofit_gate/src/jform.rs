//! Reader for jform.bin: one record per solveMLCP call captured in the game, with the J-form behind its A.
//!
//! A record is a 48-byte header (b"VSRJ", version 1, sequence u64, qpc i64, thread u32, n u32,
//! contact_rows u32, non_contact u32, blocks u32, x_len u32), then the game's A (n x n f32), b, lo, hi
//! (n f32 each), the limit dependency (n i32), J3 and JinvM3 (16 n f32 each), the blocks (row, rows,
//! body A, body B, 4 i32 each) and the reference solver's answer (x_len f32), which the gates skip.

use std::io::BufRead;
use std::path::Path;

use anyhow::{Context, bail};
use retrofit_mlcp::{Block, JForm, JROW, Problem};

use crate::record_input::{RecordInput, header_word};

const MAGIC: [u8; 4] = *b"VSRJ";
const VERSION: u32 = 1;
const HEADER_WORDS: u64 = 12;
/// VSRJ v1 does not store the size of the solver-body pool the ids index, so a record's pool is taken as one more
/// than the largest id its blocks use. The captured islands have 38 bodies; an id past this bound means a damaged
/// record.
const MAX_BODIES: usize = 1 << 16;

/// The fields of a record the gates use.
pub struct JRecord {
    pub sequence: u64,
    pub n: usize,
    pub a: Vec<f32>,
    pub b: Vec<f32>,
    pub lo: Vec<f32>,
    pub hi: Vec<f32>,
    pub dep: Vec<i32>,
    pub j: Vec<f32>,
    pub jinvm: Vec<f32>,
    pub blocks: Vec<Block>,
}

impl JRecord {
    pub fn form(&self) -> anyhow::Result<JForm<'_>> {
        let bodies = self
            .blocks
            .iter()
            .flat_map(|block| [block.body_a, block.body_b])
            .filter_map(|body| usize::try_from(body).ok())
            .max()
            .map_or(0, |body| body + 1);
        if bodies > MAX_BODIES {
            bail!("a body id of {} is past {MAX_BODIES}", bodies - 1);
        }
        Ok(JForm::new(
            self.n,
            &self.j,
            &self.jinvm,
            &self.blocks,
            bodies,
        )?)
    }

    pub fn problem(&self) -> anyhow::Result<Problem<'_>> {
        Ok(Problem::new(&self.b, &self.lo, &self.hi, &self.dep)?)
    }
}

/// Streams the records of one file, in file order.
pub struct JformReader<R> {
    input: RecordInput<R>,
}

impl JformReader<std::io::BufReader<std::fs::File>> {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        Ok(Self {
            input: RecordInput::open(path)?,
        })
    }
}

/// All records of the file, sorted by sequence: the order the game made the calls in, and the order the reference
/// solver reads them in.
pub fn read_sorted(path: &Path) -> anyhow::Result<Vec<JRecord>> {
    let mut records = JformReader::open(path)?.collect::<anyhow::Result<Vec<_>>>()?;
    if records.is_empty() {
        bail!("{}: no records", path.display());
    }
    records.sort_by_key(|record| record.sequence);
    Ok(records)
}

impl<R: BufRead> JformReader<R> {
    fn record(&mut self) -> anyhow::Result<JRecord> {
        let input = &mut self.input;
        let start = input.offset();
        let header = input.take_words(HEADER_WORDS)?;
        let word = |at: usize| header_word(&header, at);
        if header[..4] != MAGIC || word(4) != VERSION {
            bail!(
                "{}: no VSRJ v{VERSION} record at byte {start}",
                input.label()
            );
        }
        let sequence = u64::from(word(8)) | (u64::from(word(12)) << 32);
        // Every count is a u32, so no product below overflows a u64 (n * n < 2^64).
        let n = u64::from(word(28));
        let (block_count, x_len) = (u64::from(word(40)), u64::from(word(44)));
        let rows = 2 * n * JROW as u64;
        let a = input.words(n * n, f32::from_le_bytes)?;
        let b = input.words(n, f32::from_le_bytes)?;
        let lo = input.words(n, f32::from_le_bytes)?;
        let hi = input.words(n, f32::from_le_bytes)?;
        let dep = input.words(n, i32::from_le_bytes)?;
        let j = input.words(rows, f32::from_le_bytes)?;
        let jinvm = input.words(rows, f32::from_le_bytes)?;
        let blocks = input
            .words(4 * block_count, i32::from_le_bytes)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[row, rows, body_a, body_b]| {
                Ok(Block {
                    row: u32::try_from(row)?,
                    rows: u32::try_from(rows)?,
                    body_a,
                    body_b,
                })
            })
            .collect::<anyhow::Result<_>>()
            .with_context(|| {
                format!(
                    "{}: a negative block row in record {sequence}",
                    input.label()
                )
            })?;
        input.skip_words(x_len)?;
        Ok(JRecord {
            sequence,
            n: usize::try_from(n)?,
            a,
            b,
            lo,
            hi,
            dep,
            j,
            jinvm,
            blocks,
        })
    }
}

impl<R: BufRead> Iterator for JformReader<R> {
    type Item = anyhow::Result<JRecord>;

    fn next(&mut self) -> Option<Self::Item> {
        match self.input.at_end() {
            Ok(true) => None,
            Ok(false) => Some(self.record()),
            Err(error) => Some(Err(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(data: &[u8]) -> JformReader<&[u8]> {
        JformReader {
            input: RecordInput::new(data, "test".into()),
        }
    }

    fn put(out: &mut Vec<u8>, words: impl IntoIterator<Item = [u8; 4]>) {
        out.extend(words.into_iter().flatten());
    }

    fn header(sequence: u64, n: u32, blocks: u32, x_len: u32) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        put(&mut out, [VERSION.to_le_bytes()]);
        out.extend_from_slice(&sequence.to_le_bytes());
        out.extend_from_slice(&7i64.to_le_bytes());
        put(&mut out, [9, n, 2, 0, blocks, x_len].map(u32::to_le_bytes));
        out
    }

    /// One record with n = 2, two one-row blocks and a 2-float answer. Every float equals its index plus a per-field
    /// base.
    fn record(sequence: u64) -> Vec<u8> {
        let n = 2usize;
        let mut out = header(sequence, 2, 2, 2);
        let floats =
            |count: usize, base: f32| (0..count).map(move |i| (base + i as f32).to_le_bytes());
        put(&mut out, floats(n * n, 0.0));
        put(&mut out, floats(3 * n, 100.0));
        put(&mut out, [-1i32, 0].map(i32::to_le_bytes));
        put(&mut out, floats(2 * n * JROW, 200.0));
        put(&mut out, floats(2 * n * JROW, 300.0));
        put(&mut out, [0i32, 1, 0, -1, 1, 1, 0, 1].map(i32::to_le_bytes));
        put(&mut out, floats(2, 400.0));
        out
    }

    #[test]
    fn records_are_read_in_order_with_the_answer_skipped() {
        let mut data = record(5);
        data.extend(record(6));
        let records: Vec<_> = reader(&data).collect::<anyhow::Result<_>>().unwrap();
        assert_eq!(records.len(), 2);
        let first = &records[0];
        assert_eq!((first.sequence, first.n), (5, 2));
        assert_eq!(first.a, [0.0, 1.0, 2.0, 3.0]);
        assert_eq!(
            (&first.b[..], &first.lo[..], &first.hi[..]),
            (
                &[100.0, 101.0][..],
                &[102.0, 103.0][..],
                &[104.0, 105.0][..]
            )
        );
        assert_eq!(first.dep, [-1, 0]);
        assert_eq!(first.j[0], 200.0);
        assert_eq!(first.jinvm[2 * 2 * JROW - 1], 300.0 + 31.0);
        assert_eq!(
            first.blocks,
            [
                Block {
                    row: 0,
                    rows: 1,
                    body_a: 0,
                    body_b: -1
                },
                Block {
                    row: 1,
                    rows: 1,
                    body_a: 0,
                    body_b: 1
                }
            ]
        );
        assert_eq!(records[1].sequence, 6);
    }

    #[test]
    fn a_cut_or_foreign_record_is_an_error() {
        let data = record(1);
        let cut = reader(&data[..data.len() - 1]).next().unwrap();
        assert!(cut.is_err());
        let mut foreign = data.clone();
        foreign[0] = b'X';
        let foreign = reader(&foreign).next().unwrap();
        assert!(foreign.is_err());
    }

    #[test]
    fn a_huge_count_in_a_damaged_header_is_an_error_not_an_allocation() {
        for (n, blocks) in [(u32::MAX, 2), (0x0010_0000, 2), (2, u32::MAX)] {
            let mut data = header(1, n, blocks, 0);
            data.extend_from_slice(&[0; 64]);
            let result = reader(&data).next().unwrap();
            assert!(result.is_err(), "n {n}, blocks {blocks}");
        }
    }
}
