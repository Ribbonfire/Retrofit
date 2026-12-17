use std::ptr;

use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

use super::*;

#[test]
fn the_test_binary_carries_its_pdbs_codeview_signature() {
    // SAFETY: a null name asks for the running exe, mapped for the process's life.
    let base = unsafe { GetModuleHandleW(ptr::null()) };
    // SAFETY: the exe's base, a loaded PE module.
    let image = unsafe { Image::loaded(base.cast()) }.expect("the test binary's headers");
    let signature = image
        .codeview()
        .expect("rustc's MSVC link writes an RSDS record");
    assert!(signature.age >= 1);
    assert_ne!(signature.guid, [0; 16]);
}

#[test]
fn an_image_without_a_debug_directory_has_no_codeview_signature() {
    assert_eq!(Image::over(&synthetic()).codeview(), None);
}

const NT: usize = 0x40;
const IMPORTS: usize = 0x200;
const NAMES: usize = 0x240;
const SLOTS: usize = 0x260;
const DLL_NAME: usize = 0x2a0;
const HINT_NAME: usize = 0x2c0;
const SIZE: usize = 0x300;

fn put<const N: usize>(image: &mut [u8], offset: usize, bytes: [u8; N]) {
    image[offset..offset + N].copy_from_slice(&bytes);
}

// A minimal PE32+ that imports `ordinal 5` and `luaL_newstate` from LUA51.DLL.
fn synthetic() -> Vec<u8> {
    let mut image = vec![0u8; SIZE];
    put(&mut image, 0, DOS_MAGIC.to_le_bytes());
    put(&mut image, DOS_NEW_HEADER, (NT as u32).to_le_bytes());
    put(&mut image, NT, NT_SIGNATURE.to_le_bytes());
    let optional = NT + OPTIONAL_HEADER;
    put(&mut image, optional, PE32_PLUS_MAGIC.to_le_bytes());
    put(
        &mut image,
        optional + SIZE_OF_IMAGE,
        (SIZE as u32).to_le_bytes(),
    );
    put(
        &mut image,
        optional + NUMBER_OF_DIRECTORIES,
        16u32.to_le_bytes(),
    );
    let directory = optional + DIRECTORIES + IMPORT_DIRECTORY * 8;
    put(&mut image, directory, (IMPORTS as u32).to_le_bytes());
    put(&mut image, directory + 4, 40u32.to_le_bytes());
    put(
        &mut image,
        IMPORTS + IMPORT_NAMES,
        (NAMES as u32).to_le_bytes(),
    );
    put(
        &mut image,
        IMPORTS + IMPORT_DLL_NAME,
        (DLL_NAME as u32).to_le_bytes(),
    );
    put(
        &mut image,
        IMPORTS + IMPORT_SLOTS,
        (SLOTS as u32).to_le_bytes(),
    );
    put(&mut image, NAMES, (IMPORT_BY_ORDINAL | 5).to_le_bytes());
    put(&mut image, NAMES + 8, (HINT_NAME as u64).to_le_bytes());
    put(&mut image, SLOTS, 0x1111u64.to_le_bytes());
    put(&mut image, SLOTS + 8, 0x2222u64.to_le_bytes());
    put(&mut image, DLL_NAME, *b"LUA51.DLL\0");
    put(
        &mut image,
        HINT_NAME + IMPORT_NAME_AFTER_HINT,
        *b"luaL_newstate\0",
    );
    image
}

#[test]
fn finds_a_named_import_past_an_ordinal_one_and_ignores_the_dll_names_case() {
    let bytes = synthetic();
    let image = Image::over(&bytes);
    assert_eq!(image.size_of_image(), Some(SIZE));
    assert_eq!(
        image.import_slot("lua51.dll", "luaL_newstate"),
        Some(SLOTS as u32 + 8)
    );
}

#[test]
fn function_names_match_exactly() {
    let bytes = synthetic();
    let image = Image::over(&bytes);
    assert_eq!(image.import_slot("lua51.dll", "luaL_newState"), None);
    assert_eq!(image.import_slot("lua51.dll", "luaL_newstat"), None);
    assert_eq!(image.import_slot("lua51.dll", "luaL_newstatex"), None);
    assert_eq!(image.import_slot("lua5.dll", "luaL_newstate"), None);
}

#[test]
fn a_descriptor_without_a_name_table_is_skipped() {
    let mut bytes = synthetic();
    put(&mut bytes, IMPORTS + IMPORT_NAMES, 0u32.to_le_bytes());
    assert_eq!(
        Image::over(&bytes).import_slot("lua51.dll", "luaL_newstate"),
        None
    );
}

#[test]
fn damaged_images_give_none_without_reading_past_the_end() {
    let bytes = synthetic();
    for cut in [
        0,
        2,
        NT + 2,
        IMPORTS + 4,
        NAMES + 12,
        HINT_NAME + 6,
        SLOTS + 12,
    ] {
        assert_eq!(
            Image::over(&bytes[..cut]).import_slot("lua51.dll", "luaL_newstate"),
            None,
            "cut at {cut:#x}"
        );
    }
    let mut not_mz = synthetic();
    put(&mut not_mz, 0, 0u16.to_le_bytes());
    assert_eq!(
        Image::over(&not_mz).import_slot("lua51.dll", "luaL_newstate"),
        None
    );
    let mut pe32 = synthetic();
    put(&mut pe32, NT + OPTIONAL_HEADER, 0x10bu16.to_le_bytes());
    assert_eq!(
        Image::over(&pe32).import_slot("lua51.dll", "luaL_newstate"),
        None
    );
    let mut far_header = synthetic();
    put(&mut far_header, DOS_NEW_HEADER, u32::MAX.to_le_bytes());
    assert_eq!(
        Image::over(&far_header).import_slot("lua51.dll", "luaL_newstate"),
        None
    );
    let mut names_run_off_the_end = synthetic();
    put(
        &mut names_run_off_the_end,
        IMPORTS + IMPORT_NAMES,
        (SIZE as u32 - 8).to_le_bytes(),
    );
    put(
        &mut names_run_off_the_end,
        SIZE - 8,
        (HINT_NAME as u64 + 1).to_le_bytes(),
    );
    assert_eq!(
        Image::over(&names_run_off_the_end).import_slot("lua51.dll", "luaL_newstate"),
        None
    );
}

#[test]
fn the_slot_found_in_this_test_binary_holds_what_the_loader_resolved() {
    // SAFETY: a null name asks for the process's exe, which stays loaded.
    let exe = unsafe { GetModuleHandleW(ptr::null()) };
    // SAFETY: the exe's base address, loaded for the whole test.
    let image = unsafe { Image::loaded(exe.cast_const().cast()) }
        .expect("the test binary is a PE32+ image");
    let slot = image
        .import_slot("kernel32.dll", "GetModuleHandleW")
        .expect("the test binary imports GetModuleHandleW by name");
    let address = image.address(slot).expect("the slot is inside the image");
    // SAFETY: an import slot is an aligned pointer the loader wrote; nothing writes it during the test.
    let resolved = unsafe { address.cast::<usize>().read() };
    // SAFETY: kernel32 is loaded in every process; both names are NUL-terminated.
    let expected = unsafe {
        GetProcAddress(
            GetModuleHandleW(windows_sys::w!("kernel32.dll")),
            c"GetModuleHandleW".as_ptr().cast(),
        )
    };
    assert_eq!(Some(resolved), expected.map(|function| function as usize));
}

mod sections {
    use super::super::*;
    use crate::game::test_image::{
        DATA, INITIALIZED_DATA, RDATA, READ, SIZE, STAMP, TEXT, TestImage, WRITE,
    };

    #[test]
    fn identity_and_sections_come_from_the_headers() {
        let fake = TestImage::new();
        let image = fake.image();
        assert_eq!(
            image.identity(),
            Some(Identity {
                time_date_stamp: STAMP,
                size_of_image: SIZE
            })
        );
        let sections: Vec<_> = image
            .sections()
            .expect("three section headers")
            .iter()
            .map(|s| (s.rva, s.size, s.is_readable()))
            .collect();
        assert_eq!(
            sections,
            [
                (TEXT, RDATA - TEXT, true),
                (RDATA, DATA - RDATA, true),
                (DATA, SIZE - DATA, true),
            ]
        );
        assert_eq!(image.section(".rdata").map(|s| s.rva), Some(RDATA));
        assert_eq!(image.section(".rdat"), None);
        assert_eq!(image.section(".rdatax"), None);
        assert_eq!(Image::over(&[0x4d, 0x5a]).identity(), None);
        assert_eq!(Image::over(&[0x4d, 0x5a]).sections(), None);
    }

    #[test]
    fn reads_stay_inside_one_readable_section() {
        let mut fake = TestImage::new();
        fake.put_u32(RDATA - 4, 0xaabb_ccdd);
        let image = fake.image();
        assert_eq!(image.read_at::<u32>(RDATA - 4), Some(0xaabb_ccdd));
        assert_eq!(
            image.read_at::<u64>(RDATA - 4),
            None,
            "straddles .text and .rdata"
        );
        assert_eq!(
            image.read_at::<u32>(0x40),
            None,
            "the headers are no section"
        );
        assert_eq!(image.read_at::<u32>(SIZE), None);
    }

    #[test]
    fn nothing_is_read_from_a_section_whose_header_denies_reading() {
        let mut fake = TestImage::new();
        fake.put(RDATA + 0x10, b"name\0");
        fake.set_characteristics(RDATA, INITIALIZED_DATA);
        let image = fake.image();
        let rdata = image.section(".rdata").expect(".rdata is in the table");
        assert!(!rdata.is_readable());
        assert_eq!(image.read_at::<u32>(RDATA + 0x10), None);
        assert_eq!(image.scan::<u64>(rdata, 8).count(), 0);
    }

    #[test]
    fn a_section_is_writable_only_when_its_header_says_so() {
        let mut fake = TestImage::new();
        fake.set_characteristics(DATA, INITIALIZED_DATA | READ);
        let image = fake.image();
        assert!(!image.section(".data").expect(".data").is_writable());
        assert!(!image.section(".rdata").expect(".rdata").is_writable());
        fake.set_characteristics(DATA, INITIALIZED_DATA | READ | WRITE);
        assert!(fake.image().section(".data").expect(".data").is_writable());
    }

    #[test]
    fn an_absolute_address_has_an_rva_only_inside_the_image() {
        let fake = TestImage::new();
        let image = fake.image();
        assert_eq!(image.rva_of(fake.base() + u64::from(RDATA)), Some(RDATA));
        assert_eq!(image.rva_of(fake.base()), Some(0));
        assert_eq!(image.rva_of(fake.base() + u64::from(SIZE)), None);
        assert_eq!(image.rva_of(fake.base() - 1), None);
        assert_eq!(image.rva_of(u64::MAX), None);
    }

    #[test]
    fn a_scan_visits_every_stride_that_fits_in_the_section() {
        let fake = TestImage::new();
        let image = fake.image();
        let rdata = image.section(".rdata").expect(".rdata is in the table");
        let rvas: Vec<u32> = image.scan::<u64>(rdata, 8).map(|(rva, _)| rva).collect();
        assert_eq!(rvas.len(), ((DATA - RDATA) / 8) as usize);
        assert_eq!(rvas.first(), Some(&RDATA));
        assert_eq!(rvas.last(), Some(&(DATA - 8)));
    }
}
