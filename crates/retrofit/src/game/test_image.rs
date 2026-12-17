//! A synthetic PE32+ in a byte buffer with `.text`, `.rdata` and `.data`, for tests of what reads sections and
//! absolute pointers. Offsets in the buffer are the image's RVAs, and the buffer's address is its base.

use super::image::Image;

pub const TEXT: u32 = 0x1000;
pub const RDATA: u32 = 0x1800;
pub const DATA: u32 = 0x2400;
pub const SIZE: u32 = 0x3000;
pub const STAMP: u32 = 0x1234_5678;
// Section header characteristics.
pub const INITIALIZED_DATA: u32 = 0x40;
pub const READ: u32 = 0x4000_0000;
pub const WRITE: u32 = 0x8000_0000;

const NT: usize = 0x40;
const OPTIONAL_HEADER: u32 = NT as u32 + 24;
const OPTIONAL_HEADER_SIZE: u16 = 0xf0;
const NUMBER_OF_DIRECTORIES: u32 = 108;
const DIRECTORIES: u32 = 112;
const DIRECTORY_COUNT: u32 = 16;
const EXCEPTION_DIRECTORY: u32 = 3;
const FUNCTION_ENTRY_SIZE: u32 = 12;
const SECTION_TABLE: usize = NT + 24 + OPTIONAL_HEADER_SIZE as usize;
const SECTION_HEADER_SIZE: usize = 40;
const CHARACTERISTICS: u32 = 36;
const SECTIONS: [(&[u8; 8], u32, u32, u32); 3] = [
    (b".text\0\0\0", TEXT, RDATA - TEXT, 0x2000_0020 | READ),
    (b".rdata\0\0", RDATA, DATA - RDATA, INITIALIZED_DATA | READ),
    (
        b".data\0\0\0",
        DATA,
        SIZE - DATA,
        INITIALIZED_DATA | READ | WRITE,
    ),
];
// MSVC's x64 RTTI, written independently of the reader under test: a type descriptor's name at +0x10, and a
// complete object locator's signature 1.
const TYPE_NAME: u32 = 0x10;
const LOCATOR_SIGNATURE_X64: u32 = 1;

pub struct TestImage {
    bytes: Vec<u8>,
}

impl TestImage {
    pub fn new() -> Self {
        let mut image = Self {
            bytes: vec![0; SIZE as usize],
        };
        image.put(0, b"MZ");
        image.put_u32(0x3c, NT as u32);
        image.put(NT as u32, b"PE\0\0");
        image.put(NT as u32 + 6, &(SECTIONS.len() as u16).to_le_bytes());
        image.put_u32(NT as u32 + 8, STAMP);
        image.put(NT as u32 + 20, &OPTIONAL_HEADER_SIZE.to_le_bytes());
        image.put(OPTIONAL_HEADER, &0x20bu16.to_le_bytes());
        image.put_u32(OPTIONAL_HEADER + 56, SIZE);
        for (index, (name, rva, size, characteristics)) in SECTIONS.into_iter().enumerate() {
            let header = Self::section_header(index);
            image.put(header, name);
            image.put_u32(header + 8, size);
            image.put_u32(header + 12, rva);
            image.put_u32(header + CHARACTERISTICS, characteristics);
        }
        image
    }

    /// Rewrites the characteristics in the header of the section that starts at `rva` (TEXT, RDATA or DATA).
    pub fn set_characteristics(&mut self, rva: u32, characteristics: u32) {
        let index = SECTIONS
            .iter()
            .position(|&(_, start, _, _)| start == rva)
            .expect("rva is where one of the three sections starts");
        self.put_u32(
            Self::section_header(index) + CHARACTERISTICS,
            characteristics,
        );
    }

    /// A type descriptor at `at` for the class whose decorated name is `decorated`.
    pub fn put_type_descriptor(&mut self, at: u32, decorated: &str) {
        self.put(at + TYPE_NAME, decorated.as_bytes());
        self.put(at + TYPE_NAME + decorated.len() as u32, &[0]);
    }

    /// A complete object locator at `at`, pointing at itself, for the vtable at `offset` in the complete object
    /// of the class whose type descriptor is at `descriptor`.
    pub fn put_locator(&mut self, at: u32, offset: u32, descriptor: u32) {
        for (index, value) in [LOCATOR_SIGNATURE_X64, offset, 0, descriptor, 0, at]
            .into_iter()
            .enumerate()
        {
            self.put_u32(at + 4 * index as u32, value);
        }
    }

    /// A function table at `at`, one RUNTIME_FUNCTION (start, end and unwind info RVAs) per entry, named by the
    /// exception directory.
    pub fn put_function_table(&mut self, at: u32, entries: &[[u32; 3]]) {
        for (index, entry) in entries.iter().enumerate() {
            for (field, &value) in entry.iter().enumerate() {
                self.put_u32(
                    at + index as u32 * FUNCTION_ENTRY_SIZE + 4 * field as u32,
                    value,
                );
            }
        }
        let directory = OPTIONAL_HEADER + DIRECTORIES + EXCEPTION_DIRECTORY * 8;
        self.put_u32(OPTIONAL_HEADER + NUMBER_OF_DIRECTORIES, DIRECTORY_COUNT);
        self.put_u32(directory, at);
        self.put_u32(directory + 4, entries.len() as u32 * FUNCTION_ENTRY_SIZE);
    }

    pub fn put(&mut self, rva: u32, bytes: &[u8]) {
        let start = rva as usize;
        self.bytes[start..start + bytes.len()].copy_from_slice(bytes);
    }

    pub fn put_u32(&mut self, rva: u32, value: u32) {
        self.put(rva, &value.to_le_bytes());
    }

    /// An absolute pointer to `target`, as the loader would have relocated it.
    pub fn put_pointer(&mut self, rva: u32, target: u32) {
        let address = self.base() + u64::from(target);
        self.put(rva, &address.to_le_bytes());
    }

    pub fn base(&self) -> u64 {
        self.bytes.as_ptr() as u64
    }

    pub fn image(&self) -> Image {
        Image::over(&self.bytes)
    }

    fn section_header(index: usize) -> u32 {
        (SECTION_TABLE + index * SECTION_HEADER_SIZE) as u32
    }
}
