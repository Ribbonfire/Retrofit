//! Reads SM RTX's symbol table, `dxgi.symbols`, in its own "SMRTXSYM" format, version 1 (`Common/SymbolTable.cpp` in
//! its source). After the magic, the header holds the build's PDB signature and the sections' counts and offsets as
//! little-endian u32s. Then come function records `{rva, size, name offset}` and NUL-terminated undecorated names.
//! The table lists functions only, no data.

use std::fmt;

use crate::game::image::Codeview;

const MAGIC: &[u8; 8] = b"SMRTXSYM";
const VERSION: u32 = 1;
const VERSION_AT: usize = 8;
const AGE_AT: usize = 12;
const GUID_AT: usize = 16;
const COUNT_AT: usize = 36;
const FUNCTIONS_AT: usize = 48;
const STRINGS_AT: usize = 60;
const STRINGS_SIZE_AT: usize = 64;
const HEADER_SIZE: usize = 68;
const RECORD_SIZE: usize = 12;
const NAME_OFFSET_AT: usize = 8;

#[derive(Debug, PartialEq, Eq)]
pub enum SymbolsError {
    NotATable,
    Version(u32),
    /// The table belongs to a different build than the loaded `dxgi.dll`.
    OtherBuild,
    Truncated,
    Missing,
    /// More than one function carries the name.
    Ambiguous,
}

impl fmt::Display for SymbolsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotATable => f.write_str("it is no SM RTX symbol table"),
            Self::Version(version) => write!(f, "its symbol table is of version {version}, not 1"),
            Self::OtherBuild => {
                f.write_str("its symbol table is another build's than its dxgi.dll")
            }
            Self::Truncated => f.write_str("its symbol table is cut short"),
            Self::Missing => f.write_str("its symbol table has no such function"),
            Self::Ambiguous => f.write_str("its symbol table has the function twice"),
        }
    }
}

/// Returns the RVA of the single function named `name` in `table`, after checking that the table belongs to the build
/// `signature` identifies.
pub fn function_rva(table: &[u8], signature: Codeview, name: &str) -> Result<u32, SymbolsError> {
    if table.len() < HEADER_SIZE || &table[..MAGIC.len()] != MAGIC {
        return Err(SymbolsError::NotATable);
    }
    let version = u32_at(table, VERSION_AT)?;
    if version != VERSION {
        return Err(SymbolsError::Version(version));
    }
    if table[GUID_AT..GUID_AT + 16] != signature.guid || u32_at(table, AGE_AT)? != signature.age {
        return Err(SymbolsError::OtherBuild);
    }
    let count = index(u32_at(table, COUNT_AT)?)?;
    let functions = index(u32_at(table, FUNCTIONS_AT)?)?;
    let strings_at = index(u32_at(table, STRINGS_AT)?)?;
    let strings_end = strings_at
        .checked_add(index(u32_at(table, STRINGS_SIZE_AT)?)?)
        .ok_or(SymbolsError::Truncated)?;
    let strings = table
        .get(strings_at..strings_end)
        .ok_or(SymbolsError::Truncated)?;
    let mut found = None;
    for record in 0..count {
        let at = record
            .checked_mul(RECORD_SIZE)
            .and_then(|offset| offset.checked_add(functions))
            .ok_or(SymbolsError::Truncated)?;
        let name_offset = at
            .checked_add(NAME_OFFSET_AT)
            .ok_or(SymbolsError::Truncated)?;
        if !name_is(strings, index(u32_at(table, name_offset)?)?, name)? {
            continue;
        }
        if found.is_some() {
            return Err(SymbolsError::Ambiguous);
        }
        found = Some(u32_at(table, at)?);
    }
    found.ok_or(SymbolsError::Missing)
}

// Whether the NUL-terminated string at `at` is `name`. Reads no further than the length of `name` and its NUL.
fn name_is(strings: &[u8], at: usize, name: &str) -> Result<bool, SymbolsError> {
    let rest = strings.get(at..).ok_or(SymbolsError::Truncated)?;
    let candidate = &rest[..rest.len().min(name.len() + 1)];
    if candidate.len() <= name.len() && !candidate.contains(&0) {
        return Err(SymbolsError::Truncated);
    }
    Ok(candidate.strip_suffix(&[0]) == Some(name.as_bytes()))
}

fn u32_at(table: &[u8], at: usize) -> Result<u32, SymbolsError> {
    let bytes = table
        .get(at..at.checked_add(4).ok_or(SymbolsError::Truncated)?)
        .ok_or(SymbolsError::Truncated)?;
    Ok(u32::from_le_bytes(
        bytes.try_into().map_err(|_| SymbolsError::Truncated)?,
    ))
}

fn index(value: u32) -> Result<usize, SymbolsError> {
    usize::try_from(value).map_err(|_| SymbolsError::Truncated)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIGNATURE: Codeview = Codeview {
        guid: [7; 16],
        age: 425,
    };

    // A table of `functions` (rva, name), laid out as SM RTX's tool writes it.
    fn table(signature: Codeview, functions: &[(u32, &str)]) -> Vec<u8> {
        let mut strings = Vec::new();
        let mut records = Vec::new();
        for &(rva, name) in functions {
            records.extend_from_slice(&rva.to_le_bytes());
            records.extend_from_slice(&16u32.to_le_bytes());
            records.extend_from_slice(&(strings.len() as u32).to_le_bytes());
            strings.extend_from_slice(name.as_bytes());
            strings.push(0);
        }
        let functions_at = HEADER_SIZE as u32;
        let strings_at = functions_at + records.len() as u32;
        let mut out = MAGIC.to_vec();
        for word in [VERSION, signature.age] {
            out.extend_from_slice(&word.to_le_bytes());
        }
        out.extend_from_slice(&signature.guid);
        let header = [
            0,
            functions.len() as u32,
            0,
            0,
            functions_at,
            0,
            0,
            strings_at,
            strings.len() as u32,
        ];
        for word in header {
            out.extend_from_slice(&word.to_le_bytes());
        }
        assert_eq!(out.len(), HEADER_SIZE);
        out.extend_from_slice(&records);
        out.extend_from_slice(&strings);
        out
    }

    #[test]
    fn the_named_function_gives_its_rva() {
        let table = table(
            SIGNATURE,
            &[
                (0x10, "a::B"),
                (0x31_b780, "host::ShowOriginal"),
                (0x40, "c"),
            ],
        );
        assert_eq!(
            function_rva(&table, SIGNATURE, "host::ShowOriginal"),
            Ok(0x31_b780)
        );
    }

    #[test]
    fn a_name_that_only_starts_the_same_is_not_it() {
        let table = table(SIGNATURE, &[(0x10, "host::ShowOriginalUntilTraced")]);
        assert_eq!(
            function_rva(&table, SIGNATURE, "host::ShowOriginal"),
            Err(SymbolsError::Missing)
        );
    }

    #[test]
    fn a_name_held_twice_is_refused() {
        let table = table(SIGNATURE, &[(0x10, "f"), (0x20, "f")]);
        assert_eq!(
            function_rva(&table, SIGNATURE, "f"),
            Err(SymbolsError::Ambiguous)
        );
    }

    #[test]
    fn another_builds_table_is_refused() {
        let table = table(SIGNATURE, &[(0x10, "f")]);
        let other = Codeview {
            guid: SIGNATURE.guid,
            age: 426,
        };
        assert_eq!(
            function_rva(&table, other, "f"),
            Err(SymbolsError::OtherBuild)
        );
    }

    #[test]
    fn a_table_cut_short_or_of_another_kind_is_refused() {
        let whole = table(SIGNATURE, &[(0x10, "function")]);
        assert_eq!(
            function_rva(&whole[..whole.len() - 3], SIGNATURE, "function"),
            Err(SymbolsError::Truncated)
        );
        assert_eq!(
            function_rva(b"MZ", SIGNATURE, "f"),
            Err(SymbolsError::NotATable)
        );
        let mut later = whole.clone();
        later[VERSION_AT] = 2;
        assert_eq!(
            function_rva(&later, SIGNATURE, "f"),
            Err(SymbolsError::Version(2))
        );
    }
}
