//! A PE32+ image in memory, read through bounds-checked offsets: its headers, its sections and its import table.

use std::mem::size_of;

const DOS_MAGIC: u16 = 0x5a4d; // "MZ"
const DOS_NEW_HEADER: usize = 0x3c; // e_lfanew
const NT_SIGNATURE: u32 = 0x0000_4550; // "PE\0\0"
// File header fields, from the signature.
const NUMBER_OF_SECTIONS: usize = 6;
const TIME_DATE_STAMP: usize = 8;
const SIZE_OF_OPTIONAL_HEADER: usize = 20;
const OPTIONAL_HEADER: usize = 24; // after the signature and the 20-byte file header
const PE32_PLUS_MAGIC: u16 = 0x20b;
const SIZE_OF_IMAGE: usize = 56; // in the optional header
const NUMBER_OF_DIRECTORIES: usize = 108;
const DIRECTORIES: usize = 112;
const IMPORT_DIRECTORY: usize = 1;
const EXCEPTION_DIRECTORY: usize = 3;
const DEBUG_DIRECTORY: usize = 6;
const DEBUG_ENTRY_SIZE: u32 = 28;
const DEBUG_TYPE: u32 = 12;
const DEBUG_DATA_RVA: u32 = 20;
const DEBUG_TYPE_CODEVIEW: u32 = 2;
const CODEVIEW_RSDS: u32 = 0x5344_5352; // "RSDS"
const CODEVIEW_GUID: u32 = 4;
const CODEVIEW_AGE: u32 = 20;
const IMPORT_DESCRIPTOR_SIZE: usize = 20;
const IMPORT_NAMES: usize = 0; // OriginalFirstThunk
const IMPORT_DLL_NAME: usize = 12;
const IMPORT_SLOTS: usize = 16; // FirstThunk
const IMPORT_BY_ORDINAL: u64 = 1 << 63;
const IMPORT_NAME_AFTER_HINT: usize = 2;
const SECTION_HEADER_SIZE: usize = 40;
const SECTION_VIRTUAL_SIZE: usize = 8;
const SECTION_RVA: usize = 12;
const SECTION_CHARACTERISTICS: usize = 36;
const SECTION_MEM_READ: u32 = 0x4000_0000;
const SECTION_MEM_WRITE: u32 = 0x8000_0000;
const SECTION_MEM_EXECUTE: u32 = 0x2000_0000;
// `loaded` reads the header fields it needs through this window, which the loader always maps readable; an
// image whose fields lie past it is refused.
const HEADER_PAGE: usize = 0x1000;

pub struct Image {
    base: *const u8,
    size: usize,
}

/// What tells one build of an exe from another without reading the whole file: the link time stamp and the
/// size of the mapped image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub time_date_stamp: u32,
    pub size_of_image: u32,
}

/// The PDB signature the linker wrote into the image's debug directory: the GUID's 16 bytes as stored, and the
/// age. A tool's symbols match the image whose signature they carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Codeview {
    pub guid: [u8; 16],
    pub age: u32,
}

/// A section of the image as its header describes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    name: [u8; 8],
    pub rva: u32,
    pub size: u32,
    characteristics: u32,
}

impl Section {
    pub fn is_named(&self, name: &str) -> bool {
        let padded_len = self.name.iter().position(|&b| b == 0).unwrap_or(8);
        self.name[..padded_len] == *name.as_bytes()
    }

    pub fn is_readable(&self) -> bool {
        self.characteristics & SECTION_MEM_READ != 0
    }

    pub fn is_executable(&self) -> bool {
        self.characteristics & SECTION_MEM_EXECUTE != 0
    }

    pub fn is_writable(&self) -> bool {
        self.characteristics & SECTION_MEM_WRITE != 0
    }

    /// Whether `len` bytes from `rva` lie inside the section.
    pub fn contains(&self, rva: u32, len: usize) -> bool {
        let (start, end) = (
            u64::from(self.rva),
            u64::from(self.rva) + u64::from(self.size),
        );
        let rva = u64::from(rva);
        rva >= start && rva.saturating_add(len as u64) <= end
    }
}

/// A value any bytes make, so the image's can be read as one.
///
/// # Safety
/// Every bit pattern of the type's size is a value of it, and it has no padding.
pub unsafe trait Plain: Copy {}

// SAFETY: integers hold any bits and have no padding.
unsafe impl Plain for u8 {}
// SAFETY: as above.
unsafe impl Plain for u16 {}
// SAFETY: as above.
unsafe impl Plain for u32 {}
// SAFETY: as above.
unsafe impl Plain for i32 {}
// SAFETY: as above.
unsafe impl Plain for u64 {}
// SAFETY: an array is its elements in a row, with nothing between them.
unsafe impl<T: Plain, const LEN: usize> Plain for [T; LEN] {}

impl Image {
    /// The image of a module the loader mapped at `base`.
    ///
    /// # Safety
    /// `base` is the base address of a loaded PE module that stays loaded while the `Image` is used, and every
    /// byte the `Image` reads is readable. The loader maps each section with the protection its header asks for,
    /// so this holds for the headers, for the import table, which the loader itself walked to fill the import
    /// slots, and for every section whose header says it is readable (the only ones `read_at`, `read_array` and
    /// `scan` read); it is not promised for every page of the image.
    pub unsafe fn loaded(base: *const u8) -> Option<Self> {
        let headers = Self {
            base,
            size: HEADER_PAGE,
        };
        let size = headers.size_of_image()?;
        Some(Self { base, size })
    }

    #[cfg(test)]
    pub(crate) fn over(bytes: &[u8]) -> Self {
        Self {
            base: bytes.as_ptr(),
            size: bytes.len(),
        }
    }

    /// The address of `rva`, or None past the image's end.
    pub fn address(&self, rva: u32) -> Option<*const u8> {
        let offset = usize::try_from(rva).ok()?;
        // SAFETY: the offset is inside the image, so the pointer stays inside one mapped allocation.
        (offset < self.size).then(|| unsafe { self.base.add(offset) })
    }

    /// The address of `rva` as a number, for a function's pointer or a patch site.
    pub fn place(&self, rva: u32) -> Option<usize> {
        self.address(rva).map(|address| address as usize)
    }

    /// Where the image starts in memory: what the absolute pointers inside it are relative to.
    pub fn base(&self) -> usize {
        self.base as usize
    }

    /// The RVA of the absolute address `address`, when it lies inside the image.
    pub fn rva_of(&self, address: u64) -> Option<u32> {
        let rva = u32::try_from(address.checked_sub(self.base as u64)?).ok()?;
        self.address(rva).map(|_| rva)
    }

    pub fn identity(&self) -> Option<Identity> {
        let nt = self.nt_headers()?;
        Some(Identity {
            time_date_stamp: self.read_u32(nt + TIME_DATE_STAMP)?,
            size_of_image: self.read_u32(nt + OPTIONAL_HEADER + SIZE_OF_IMAGE)?,
        })
    }

    /// The section headers in their order; None when the table runs past the image.
    pub fn sections(&self) -> Option<Vec<Section>> {
        let nt = self.nt_headers()?;
        let count = usize::from(self.read_u16(nt + NUMBER_OF_SECTIONS)?);
        let table =
            nt + OPTIONAL_HEADER + usize::from(self.read_u16(nt + SIZE_OF_OPTIONAL_HEADER)?);
        (0..count)
            .map(|index| {
                let header = table + index * SECTION_HEADER_SIZE;
                Some(Section {
                    name: self.read(header)?,
                    size: self.read_u32(header + SECTION_VIRTUAL_SIZE)?,
                    rva: self.read_u32(header + SECTION_RVA)?,
                    characteristics: self.read_u32(header + SECTION_CHARACTERISTICS)?,
                })
            })
            .collect()
    }

    pub fn section(&self, name: &str) -> Option<Section> {
        self.sections()?
            .into_iter()
            .find(|section| section.is_named(name))
    }

    /// The `T` at `rva`, when it lies inside one readable section.
    pub fn read_at<T: Plain>(&self, rva: u32) -> Option<T> {
        self.within(rva, size_of::<T>(), Section::is_readable)
            .then_some(())?;
        self.read(usize::try_from(rva).ok()?)
    }

    /// Whether the NUL-terminated name at `rva`, inside `section` (readable), is `expected`.
    pub fn has_name_in(&self, section: Section, rva: u32, expected: &str) -> bool {
        section.is_readable()
            && section.contains(rva, expected.len() + 1)
            && usize::try_from(rva).is_ok_and(|start| self.name_is(start, expected, false))
    }

    /// Every `T` at `step`-byte strides through `section` with its RVA, or nothing when the section is not
    /// readable.
    pub fn scan<T: Plain>(
        &self,
        section: Section,
        step: usize,
    ) -> impl Iterator<Item = (u32, T)> + '_ {
        let start = usize::try_from(section.rva).unwrap_or(usize::MAX);
        let stop = if section.is_readable() {
            start
                .saturating_add(section.size as usize)
                .checked_sub(size_of::<T>())
                .map_or(start, |last| last + 1)
        } else {
            start
        };
        (start..stop)
            .step_by(step.max(1))
            .filter_map(|offset| Some((u32::try_from(offset).ok()?, self.read(offset)?)))
    }

    /// `count` consecutive `T`s from `rva`, when they all lie inside one readable section.
    pub fn read_array<T: Plain>(&self, rva: u32, count: usize) -> Option<Vec<T>> {
        self.within(
            rva,
            count.checked_mul(size_of::<T>())?,
            Section::is_readable,
        )
        .then_some(())?;
        let start = usize::try_from(rva).ok()?;
        (0..count)
            .map(|index| self.read(start + index * size_of::<T>()))
            .collect()
    }

    /// The CodeView (RSDS) signature in the debug directory, if the image has one in a readable section.
    pub fn codeview(&self) -> Option<Codeview> {
        let (table, size) = self.directory(DEBUG_DIRECTORY)?;
        (0..size / DEBUG_ENTRY_SIZE).find_map(|at| {
            let entry = table.checked_add(at * DEBUG_ENTRY_SIZE)?;
            if self.read_at::<u32>(entry.checked_add(DEBUG_TYPE)?)? != DEBUG_TYPE_CODEVIEW {
                return None;
            }
            let data = self.read_at::<u32>(entry.checked_add(DEBUG_DATA_RVA)?)?;
            (self.read_at::<u32>(data)? == CODEVIEW_RSDS).then_some(())?;
            Some(Codeview {
                guid: self.read_at(data.checked_add(CODEVIEW_GUID)?)?,
                age: self.read_at(data.checked_add(CODEVIEW_AGE)?)?,
            })
        })
    }

    /// The exception directory, the function table .pdata holds: its RVA and size.
    pub fn exception_directory(&self) -> Option<(u32, u32)> {
        self.directory(EXCEPTION_DIRECTORY)
    }

    /// Whether `len` bytes at `rva` lie inside one section of this `kind`.
    pub fn within(&self, rva: u32, len: usize, kind: fn(&Section) -> bool) -> bool {
        self.sections().is_some_and(|sections| {
            sections
                .iter()
                .any(|section| kind(section) && section.contains(rva, len))
        })
    }

    /// The RVA of the import slot the loader fills for `dll!function`, found by name (the DLL's name in any case).
    /// None when the image does not import it by name.
    pub fn import_slot(&self, dll: &str, function: &str) -> Option<u32> {
        let (table, _) = self.directory(IMPORT_DIRECTORY)?;
        let mut descriptor = usize::try_from(table).ok()?;
        // The table ends with an all-zero descriptor; a damaged one ends at the image's end instead.
        loop {
            let names = self.read_rva(descriptor + IMPORT_NAMES)?;
            let dll_name = self.read_rva(descriptor + IMPORT_DLL_NAME)?;
            let slots = self.read_rva(descriptor + IMPORT_SLOTS)?;
            if names == 0 && dll_name == 0 && slots == 0 {
                return None;
            }
            // A DLL may appear in several descriptors (an import library and raw-dylib both list kernel32), and
            // one without a name table (OriginalFirstThunk 0) cannot be searched by name.
            if names != 0
                && self.name_is(dll_name, dll, true)
                && let Some(slot) = self.find_in_thunks(names, slots, function)
            {
                return Some(slot);
            }
            descriptor = descriptor.checked_add(IMPORT_DESCRIPTOR_SIZE)?;
        }
    }

    fn find_in_thunks(&self, names: usize, slots: usize, function: &str) -> Option<u32> {
        let mut offset = 0usize;
        loop {
            let name_entry = self.read_u64(names.checked_add(offset)?)?;
            if name_entry == 0 {
                return None;
            }
            if name_entry & IMPORT_BY_ORDINAL == 0 {
                let name = usize::try_from(name_entry)
                    .ok()?
                    .checked_add(IMPORT_NAME_AFTER_HINT)?;
                if self.name_is(name, function, false) {
                    let slot = slots.checked_add(offset)?;
                    self.read_u64(slot)?;
                    return u32::try_from(slot).ok();
                }
            }
            offset = offset.checked_add(size_of::<u64>())?;
        }
    }

    fn nt_headers(&self) -> Option<usize> {
        if self.read_u16(0)? != DOS_MAGIC {
            return None;
        }
        let nt = usize::try_from(self.read_u32(DOS_NEW_HEADER)?).ok()?;
        let is_pe32_plus = self.read_u32(nt)? == NT_SIGNATURE
            && self.read_u16(nt + OPTIONAL_HEADER)? == PE32_PLUS_MAGIC;
        is_pe32_plus.then_some(nt)
    }

    fn size_of_image(&self) -> Option<usize> {
        let nt = self.nt_headers()?;
        usize::try_from(self.read_u32(nt + OPTIONAL_HEADER + SIZE_OF_IMAGE)?).ok()
    }

    fn directory(&self, index: usize) -> Option<(u32, u32)> {
        let optional = self.nt_headers()? + OPTIONAL_HEADER;
        let count = usize::try_from(self.read_u32(optional + NUMBER_OF_DIRECTORIES)?).ok()?;
        if index >= count {
            return None;
        }
        let entry = optional + DIRECTORIES + index * 8;
        let (rva, size) = (self.read_u32(entry)?, self.read_u32(entry + 4)?);
        (rva != 0).then_some((rva, size))
    }

    // Whether the NUL-terminated ASCII name at `start` is `expected`.
    fn name_is(&self, start: usize, expected: &str, ignore_case: bool) -> bool {
        let expected = expected.as_bytes();
        for (offset, &want) in expected.iter().enumerate() {
            let Some(have) = self.read_u8(start + offset) else {
                return false;
            };
            let same = if ignore_case {
                have.eq_ignore_ascii_case(&want)
            } else {
                have == want
            };
            if !same {
                return false;
            }
        }
        self.read_u8(start + expected.len()) == Some(0)
    }

    fn read_u8(&self, offset: usize) -> Option<u8> {
        self.read(offset)
    }

    fn read_u16(&self, offset: usize) -> Option<u16> {
        self.read(offset)
    }

    fn read_u32(&self, offset: usize) -> Option<u32> {
        self.read(offset)
    }

    fn read_u64(&self, offset: usize) -> Option<u64> {
        self.read(offset)
    }

    // A 32-bit RVA field as an offset into the image.
    fn read_rva(&self, offset: usize) -> Option<usize> {
        usize::try_from(self.read_u32(offset)?).ok()
    }

    fn read<T: Plain>(&self, offset: usize) -> Option<T> {
        let end = offset.checked_add(size_of::<T>())?;
        if end > self.size {
            return None;
        }
        // SAFETY: [offset, end) lies inside the image, and `loaded`'s contract (or `over`'s slice) makes the bytes
        // read here readable; any bytes make a `Plain` value, and the read is unaligned because PE fields need not be.
        Some(unsafe { self.base.add(offset).cast::<T>().read_unaligned() })
    }
}

#[cfg(test)]
mod tests;
