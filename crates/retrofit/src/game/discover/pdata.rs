//! The exe's function table (.pdata): one RUNTIME_FUNCTION (start, end, unwind info) per function, or per fragment the
//! compiler split off a function, sorted by start. A fragment's unwind info chains to its parent's entry.

use crate::game::image::Image;

// UNWIND_INFO: version and flags in its first byte, the count of unwind codes in its third; after the codes (padded to
// an even count) a chained entry's RUNTIME_FUNCTION.
const FLAGS_SHIFT: u8 = 3;
const UNW_FLAG_CHAININFO: u8 = 0x4;
const CODE_COUNT: u32 = 2;
const CODES: u32 = 4;
const CODE_SIZE: u32 = 2;
// No compiler chains this deep; a longer chain is a damaged table.
const MAX_CHAIN: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub begin: u32,
    pub end: u32,
    unwind: u32,
}

impl Entry {
    pub fn len(self) -> u32 {
        self.end.saturating_sub(self.begin)
    }
}

pub struct FunctionTable {
    entries: Vec<Entry>,
}

impl FunctionTable {
    /// The table as the exception directory describes it; None when it is missing or not readable.
    pub fn of(image: &Image) -> Option<Self> {
        let (rva, size) = image.exception_directory()?;
        let raw: Vec<[u32; 3]> = image.read_array(rva, size as usize / size_of::<[u32; 3]>())?;
        let entries: Vec<Entry> = raw
            .into_iter()
            .map(|[begin, end, unwind]| Entry { begin, end, unwind })
            .collect();
        entries
            .is_sorted_by_key(|entry| entry.begin)
            .then_some(Self { entries })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The entry whose range holds `rva`.
    pub fn holding(&self, rva: u32) -> Option<Entry> {
        let after = self.entries.partition_point(|entry| entry.begin <= rva);
        let entry = self.entries[..after].last()?;
        (rva < entry.end).then_some(*entry)
    }

    /// Whether the entry is a fragment, its unwind info chaining to a parent; None when the info is unreadable.
    pub fn is_fragment(image: &Image, entry: Entry) -> Option<bool> {
        let flags: u8 = image.read_at(entry.unwind)?;
        Some((flags >> FLAGS_SHIFT) & UNW_FLAG_CHAININFO != 0)
    }

    /// The start of the function holding `rva`: its entry's, or that of the entry its fragment chain ends at.
    pub fn root_of(&self, image: &Image, rva: u32) -> Option<u32> {
        let mut entry = self.holding(rva)?;
        for _ in 0..MAX_CHAIN {
            if !Self::is_fragment(image, entry)? {
                return Some(entry.begin);
            }
            let codes = u32::from(image.read_at::<u8>(entry.unwind.checked_add(CODE_COUNT)?)?);
            let parent = entry
                .unwind
                .checked_add(CODES + CODE_SIZE * (codes + (codes & 1)))?;
            let [begin, end, unwind]: [u32; 3] = image.read_at(parent)?;
            entry = Entry { begin, end, unwind };
        }
        None
    }
}
