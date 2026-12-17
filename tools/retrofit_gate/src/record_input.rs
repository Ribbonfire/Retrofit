//! A byte stream of captured records, read field by field.
//!
//! The counts in a capture header are not trusted: every field is read through a buffer that grows only as bytes
//! arrive, so a damaged count ends in a "record cut" error, never in an allocation the file cannot back.

use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use anyhow::{Context, bail};

pub struct RecordInput<R> {
    input: R,
    label: String,
    offset: u64,
}

impl RecordInput<BufReader<File>> {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        Ok(Self::new(BufReader::new(file), path.display().to_string()))
    }
}

impl<R: BufRead> RecordInput<R> {
    pub fn new(input: R, label: String) -> Self {
        Self {
            input,
            label,
            offset: 0,
        }
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn offset(&self) -> u64 {
        self.offset
    }

    pub fn at_end(&mut self) -> anyhow::Result<bool> {
        let rest = self
            .input
            .fill_buf()
            .with_context(|| format!("{}: reading at byte {}", self.label, self.offset))?;
        Ok(rest.is_empty())
    }

    fn byte_len(&self, words: u64) -> anyhow::Result<u64> {
        words.checked_mul(4).with_context(|| {
            format!(
                "{}: a field of {words} words at byte {}",
                self.label, self.offset
            )
        })
    }

    /// The next `count` 4-byte words, as bytes.
    pub fn take_words(&mut self, count: u64) -> anyhow::Result<Vec<u8>> {
        let len = self.byte_len(count)?;
        let mut bytes = Vec::new();
        let got = (&mut self.input)
            .take(len)
            .read_to_end(&mut bytes)
            .with_context(|| format!("{}: reading at byte {}", self.label, self.offset))?;
        self.offset += got as u64;
        if got as u64 != len {
            bail!("{}: record cut at byte {}", self.label, self.offset);
        }
        Ok(bytes)
    }

    /// The next `count` words, each decoded from its little-endian bytes.
    pub fn words<T>(&mut self, count: u64, decode: fn([u8; 4]) -> T) -> anyhow::Result<Vec<T>> {
        Ok(self
            .take_words(count)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&w| decode(w))
            .collect())
    }

    pub fn skip_words(&mut self, count: u64) -> anyhow::Result<()> {
        let len = self.byte_len(count)?;
        let skipped = std::io::copy(&mut (&mut self.input).take(len), &mut std::io::sink())
            .with_context(|| format!("{}: reading at byte {}", self.label, self.offset))?;
        self.offset += skipped;
        if skipped != len {
            bail!("{}: record cut at byte {}", self.label, self.offset);
        }
        Ok(())
    }
}

/// The little-endian u32 at byte `at` of a header.
pub fn header_word(header: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
}
