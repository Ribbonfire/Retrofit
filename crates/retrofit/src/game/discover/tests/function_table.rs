//! The function table and body matching, over four entries: A (0x1000), B (0x1100, chained to A with no unwind codes),
//! C (0x1200, one unwind code, chained to B) and D (0x1300, chained to itself).

use super::*;

const TABLE: u32 = RDATA + 0x400;
const UNWIND_A: u32 = RDATA + 0x500;
const UNWIND_B: u32 = RDATA + 0x510;
const UNWIND_C: u32 = RDATA + 0x530;
const UNWIND_D: u32 = RDATA + 0x550;
// UNWIND_INFO's first byte: version 1, and UNW_FLAG_CHAININFO (4) in the flags above the version's three bits.
const PLAIN: u8 = 0x01;
const CHAINED: u8 = 0x01 | 0x4 << 3;
const A: [u32; 3] = [TEXT, TEXT + 0x40, UNWIND_A];
const B: [u32; 3] = [TEXT + 0x100, TEXT + 0x120, UNWIND_B];
const C: [u32; 3] = [TEXT + 0x200, TEXT + 0x210, UNWIND_C];
const D: [u32; 3] = [TEXT + 0x300, TEXT + 0x310, UNWIND_D];

fn put_entry(image: &mut TestImage, at: u32, entry: [u32; 3]) {
    for (index, value) in entry.into_iter().enumerate() {
        image.put_u32(at + 4 * index as u32, value);
    }
}

fn with_table() -> TestImage {
    let mut image = TestImage::new();
    image.put_function_table(TABLE, &[A, B, C, D]);
    image.put(UNWIND_A, &[PLAIN, 0, 0, 0]);
    image.put(UNWIND_B, &[CHAINED, 0, 0, 0]);
    put_entry(&mut image, UNWIND_B + 4, A);
    // One code, padded to two: the parent entry starts 4 + 2 * 2 bytes in.
    image.put(UNWIND_C, &[CHAINED, 0, 1, 0]);
    put_entry(&mut image, UNWIND_C + 8, B);
    image.put(UNWIND_D, &[CHAINED, 0, 0, 0]);
    put_entry(&mut image, UNWIND_D + 4, D);
    for at in TEXT..TEXT + 0x400 {
        image.put(at, &[(at.wrapping_mul(7) + 3) as u8]);
    }
    image
}

#[test]
fn holding_finds_the_entry_whose_range_holds_the_rva() {
    let image = with_table();
    let table = FunctionTable::of(&image.image()).expect("a table");
    assert_eq!(table.entries().len(), 4);
    let begin = |rva| table.holding(rva).map(|entry| entry.begin);
    assert_eq!(begin(TEXT), Some(TEXT));
    assert_eq!(begin(TEXT + 0x3f), Some(TEXT));
    assert_eq!(begin(TEXT + 0x40), None, "the end is outside");
    assert_eq!(begin(TEXT - 1), None);
    assert_eq!(begin(TEXT + 0x10f), Some(TEXT + 0x100));
}

#[test]
fn a_fragments_root_is_where_its_chain_ends() {
    let image = with_table();
    let image = image.image();
    let table = FunctionTable::of(&image).expect("a table");
    assert_eq!(table.root_of(&image, TEXT + 0x10), Some(TEXT));
    assert_eq!(table.root_of(&image, TEXT + 0x105), Some(TEXT));
    assert_eq!(table.root_of(&image, TEXT + 0x20f), Some(TEXT));
    let entry = |rva| table.holding(rva).expect("an entry");
    assert_eq!(FunctionTable::is_fragment(&image, entry(TEXT)), Some(false));
    assert_eq!(
        FunctionTable::is_fragment(&image, entry(TEXT + 0x100)),
        Some(true)
    );
}

#[test]
fn a_chain_that_never_ends_has_no_root() {
    let image = with_table();
    let image = image.image();
    let table = FunctionTable::of(&image).expect("a table");
    assert_eq!(table.root_of(&image, TEXT + 0x300), None);
}

#[test]
fn an_unsorted_table_is_refused() {
    let mut image = TestImage::new();
    image.put_function_table(TABLE, &[B, A]);
    assert!(FunctionTable::of(&image.image()).is_none());
}

#[test]
fn the_digest_ignores_its_fields_and_nothing_else() {
    let mut image = with_table();
    let digest = |image: &TestImage| {
        body::digest(&image.image(), TEXT, &[(0, 0x40)], &[(0x10, 4)], &[], &[]).expect("readable")
    };
    let before = digest(&image);
    image.put(TEXT + 0x10, &[0xaa, 0xbb, 0xcc, 0xdd]);
    assert_eq!(digest(&image), before, "inside the field");
    image.put(TEXT + 0x14, &[0xee]);
    assert_ne!(digest(&image), before, "right after it");
}

// The same 0x40 bytes of code at two roots, each with an RVA at 0x30 leading `to` bytes into its own copy.
fn moved_copies(to_first: u32, to_second: u32) -> TestImage {
    const SECOND: u32 = TEXT + 0x200;
    let mut image = TestImage::new();
    let code: Vec<u8> = (0..0x40u8).map(|byte| byte.wrapping_mul(7)).collect();
    image.put(TEXT, &code);
    image.put(SECOND, &code);
    image.put_u32(TEXT + 0x30, TEXT + to_first);
    image.put_u32(SECOND + 0x30, SECOND + to_second);
    image
}

#[test]
fn the_digest_hashes_an_rva_of_its_own_as_its_distance_from_the_root() {
    let digest = |image: &TestImage, root| {
        body::digest(&image.image(), root, &[(0, 0x40)], &[], &[0x30], &[]).expect("readable")
    };
    let moved = moved_copies(0x08, 0x08);
    assert_eq!(
        digest(&moved, TEXT),
        digest(&moved, TEXT + 0x200),
        "moved whole"
    );
    let retargeted = moved_copies(0x08, 0x0c);
    assert_ne!(
        digest(&retargeted, TEXT),
        digest(&retargeted, TEXT + 0x200),
        "an entry that leads elsewhere"
    );
    let raw = |image: &TestImage, root| {
        body::digest(&image.image(), root, &[(0, 0x40)], &[], &[], &[]).expect("readable")
    };
    assert_ne!(
        raw(&moved, TEXT),
        raw(&moved, TEXT + 0x200),
        "hashed raw, a moved RVA differs"
    );
    assert_eq!(
        body::digest(&moved.image(), TEXT, &[(0, 0x40)], &[], &[0x3e], &[]),
        None,
        "an RVA past its range"
    );
}

#[test]
fn the_digest_hashes_data_tables_by_their_distance_from_the_first() {
    let digest = |first: u32, second: u32, data: &[u32]| {
        let mut image = with_table();
        image.put_u32(TEXT + 0x10, first);
        image.put_u32(TEXT + 0x20, second);
        body::digest(&image.image(), TEXT, &[(0, 0x40)], &[], &[], data)
    };
    let tables = [0x10, 0x20];
    let before = digest(0x5000, 0x5040, &tables).expect("readable");
    assert_eq!(digest(0x6000, 0x6040, &tables), Some(before), "moved whole");
    assert_ne!(digest(0x5000, 0x5050, &tables), Some(before), "moved apart");
    assert_eq!(
        digest(0x5000, 0x5040, &[0x10, 0x3e]),
        None,
        "an RVA past its range"
    );
}

#[test]
fn the_digest_covers_each_ranges_shape() {
    let image = with_table();
    let image = image.image();
    assert_ne!(
        body::digest(&image, TEXT, &[(0, 0x20), (0x20, 0x20)], &[], &[], &[]),
        body::digest(&image, TEXT, &[(0, 0x40)], &[], &[], &[])
    );
}

#[test]
fn bytes_out_of_reach_give_no_digest() {
    let image = with_table();
    let image = image.image();
    assert_eq!(
        body::digest(&image, SIZE - 0x10, &[(0, 0x20)], &[], &[], &[]),
        None
    );
    assert_eq!(
        body::digest(&image, TEXT, &[(0, 0x40)], &[(0x3e, 4)], &[], &[]),
        None,
        "a field past its range"
    );
}

#[test]
fn a_body_matches_with_its_shape_and_digest_only() {
    let image = with_table();
    let image = image.image();
    let table = FunctionTable::of(&image).expect("a table");
    const RANGES: &[(u32, u32)] = &[(0, 0x40), (0x100, 0x20)];
    let digest = body::digest(&image, TEXT, RANGES, &[], &[], &[]).expect("readable");
    let function = |leaf, ranges, digest| Function {
        name: "f",
        route: Route::ByHash,
        leaf,
        ranges,
        fields: &[],
        based: &[],
        data: &[],
        digest,
    };
    let matches = |function: &Function| body::matches(&image, &table, function, TEXT);
    assert!(matches(&function(false, RANGES, digest)));
    assert!(!matches(&function(false, RANGES, digest ^ 1)));
    assert!(!matches(&function(true, RANGES, digest)), "it has an entry");
    assert!(
        !matches(&function(false, &[(0, 0x40), (0x100, 0x21)], digest)),
        "a fragment of another length"
    );
    let leaf_root = TEXT + 0x400;
    let leaf_digest =
        body::digest(&image, leaf_root, &[(0, 0x10)], &[], &[], &[]).expect("readable");
    let leaf = function(true, &[(0, 0x10)], leaf_digest);
    assert!(body::matches(&image, &table, &leaf, leaf_root));
}

#[test]
fn a_body_whose_function_table_entry_grew_does_not_match() {
    const RANGES: &[(u32, u32)] = &[(0, 0x40), (0x100, 0x20)];
    let mut image = with_table();
    let function = Function {
        name: "f",
        route: Route::ByHash,
        leaf: false,
        ranges: RANGES,
        fields: &[],
        based: &[],
        data: &[],
        digest: body::digest(&image.image(), TEXT, RANGES, &[], &[], &[]).expect("readable"),
    };
    // A's entry grows by 8 bytes; the bytes the ranges cover stay the same.
    put_entry(&mut image, TABLE, [A[0], A[1] + 8, A[2]]);
    let image = image.image();
    let table = FunctionTable::of(&image).expect("a table");
    assert!(!body::matches(&image, &table, &function, TEXT));
}
