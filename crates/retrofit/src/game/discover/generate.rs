//! Generates `reference.rs` from the reference build's exe, following `spec`'s routes.
//!
//! For each function it records the root, the ranges (.pdata entries and chained fragments, or a leaf's code up to its
//! last `ret` or tail jump), the fields the digest zeroes, the RVAs hashed relative to the root, and the digest. The
//! fields and RVAs come from decoding the code; this is the only place an x86 decoder runs. It also records each
//! place's offset, taken from the known table, and the shape of the tick reads. Everything taken from the known table
//! is checked against the exe on the way.
//!
//! It runs as an ignored test, through `cargo xtask reference <folder with the exes>`. With `RETROFIT_WRITE_REFERENCE`
//! set it writes the file; otherwise it fails while the file differs from what it would write.

mod decode;
mod emit;

use std::path::Path;

use iced_x86::{Decoder, DecoderOptions};

pub use decode::inside;
use decode::{Masks, leaf_extent, masks};
use emit::emit;

use super::body;
use super::pdata::{Entry, FunctionTable};
use super::routes::{CALL, JUMP, held_table, lea, rel32};
use super::spec::{
    FUNCTIONS, Hop, PLACES, READS_IMAGE_BASE, REFERENCE, TICK_COUNTERS_KNOWN, TICK_READER,
    TICK_READS,
};
use crate::game::build::{KNOWN, KnownBuild};
use crate::game::image::Image;
use crate::game::rtti;
use crate::game::stored_exe::stored;

const WRITE_VARIABLE: &str = "RETROFIT_WRITE_REFERENCE";
const LONGEST_INSTRUCTION: usize = 15;

/// A function as the reference exe has it.
struct Body {
    leaf: bool,
    ranges: Vec<(u32, u32)>,
    fields: Vec<(u32, u8)>,
    based: Vec<u32>,
    data: Vec<u32>,
    digest: u64,
}

/// reference.rs as the reference exe gives it.
fn generate(image: &Image, known: &KnownBuild) -> String {
    assert_eq!(
        image.identity(),
        Some(known.identity),
        "the exe is not {}",
        known.version
    );
    let table = FunctionTable::of(image).expect("the reference exe has a function table");
    let fragments = fragments(image, &table);
    let mut roots: Vec<u32> = Vec::with_capacity(FUNCTIONS.len());
    for (at, function) in FUNCTIONS.iter().enumerate() {
        let root = follow(image, &table, known, &roots, at, &function.hop);
        roots.push(root);
    }
    let bodies: Vec<Body> = roots
        .iter()
        .zip(FUNCTIONS.iter())
        .map(|(&root, function)| {
            let reads_base = READS_IMAGE_BASE.contains(&function.ident);
            body_at(image, &table, &fragments, root, reads_base)
        })
        .collect();
    let offsets: Vec<u32> = PLACES
        .iter()
        .map(|place| {
            let function = index_of(place.function, FUNCTIONS.len());
            let offset = known_rva(known, place.known)
                .checked_sub(roots[function])
                .unwrap_or_else(|| panic!("{} is before its function", place.known));
            assert!(
                inside(&bodies[function].ranges, offset, place.len),
                "{} is outside {}",
                place.known,
                FUNCTIONS[function].name
            );
            offset
        })
        .collect();
    let tick_reads = tick_reads(image, known, &roots, &bodies);
    emit(known.version, &bodies, &offsets, &tick_reads)
}

// The function `FUNCTIONS[at]`'s root, reached from the functions before it.
fn follow(
    image: &Image,
    table: &FunctionTable,
    known: &KnownBuild,
    roots: &[u32],
    at: usize,
    hop: &Hop,
) -> u32 {
    let name = FUNCTIONS[at].name;
    let earlier = |ident| roots[index_of(ident, at)];
    match *hop {
        Hop::RttiSlot { class, slot } => {
            let vtable = rtti::primary_vtable(image, class)
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            slot_holds(image, vtable, slot, name)
        }
        Hop::HeldSlot {
            function,
            held_at,
            slot,
        } => {
            let vtable = held_table(image, earlier(function), held_at)
                .unwrap_or_else(|why| panic!("{name}: {why:?}"));
            slot_holds(image, vtable, slot, name)
        }
        Hop::SingleCallerOf { function, call_at } => {
            let target = earlier(function);
            let callers: Vec<Entry> = table
                .entries()
                .iter()
                .filter(|entry| rel32(image, entry.begin + call_at, CALL) == Ok(target))
                .copied()
                .collect();
            match callers.as_slice() {
                [caller] => caller.begin,
                _ => panic!("{name}: {} callers, not one", callers.len()),
            }
        }
        Hop::CallIn { function, offset } => rel32(image, earlier(function) + offset, CALL)
            .unwrap_or_else(|why| panic!("{name}: {why:?}")),
        Hop::JumpIn { function, offset } => {
            let target = rel32(image, earlier(function) + offset, JUMP)
                .unwrap_or_else(|why| panic!("{name}: {why:?}"));
            table.root_of(image, target).unwrap_or(target)
        }
        Hop::LeaIn { function, offset } => {
            lea(image, earlier(function) + offset).unwrap_or_else(|why| panic!("{name}: {why:?}"))
        }
        Hop::ByHash { seed } => table
            .root_of(image, known_rva(known, seed))
            .unwrap_or_else(|| panic!("{name}: no function holds {seed}")),
    }
}

fn slot_holds(image: &Image, vtable: u32, slot: u32, name: &str) -> u32 {
    let rva = rtti::slot_rva(vtable, slot).unwrap_or_else(|| panic!("{name}: slot {slot}"));
    let value: u64 = image
        .read_at(rva)
        .unwrap_or_else(|| panic!("{name}: slot {slot} unreadable"));
    image
        .rva_of(value)
        .unwrap_or_else(|| panic!("{name}: slot {slot} holds {value:#x}"))
}

// The index of the function named `ident`, which must come before `before`.
fn index_of(ident: &str, before: usize) -> usize {
    let at = FUNCTIONS
        .iter()
        .position(|function| function.ident == ident)
        .unwrap_or_else(|| panic!("no function {ident}"));
    assert!(at < before, "{ident} must come earlier in the table");
    at
}

fn known_rva(known: &KnownBuild, name: &str) -> u32 {
    [
        known.solver,
        known.full_mode,
        known.hold,
        known.senders,
        known.manifolds,
        known.tree_pairs,
        known.trigger_contacts,
        known.trigger_pairs,
        known.body_index,
        known.impulse_queue,
        known.trigger_walk,
        known.trigger_once,
        known.part_cull,
        known.buoyancy,
        known.tree_insert,
        known.sensor_keep,
        known.lift_aim,
        known.lift_place,
        known.ignored_touch,
        known.cell_search,
        known.thruster_ray,
        known.texture_mark,
        known.light_place,
        known.weld_aim,
        known.row_solve,
        known.level_hold,
        known.page_rows,
        known.display_page,
        known.client_page,
        known.on_off_row,
        known.popup,
        known.alert,
        known.readout,
        known.readout_row,
        known.menu_line,
        known.mods_menu,
        known.backpack_none,
        known.gender_toggle,
        known.pieces,
        known.piece_icons,
        known.piece_wire,
        known.piece_layers,
        known.piece_names,
        known.piece_parts,
        known.piece_redress,
        known.big_maps,
        known.streamed_terrain,
        known.editor_play,
        known.tile_editor,
        known.mygui,
    ]
    .iter()
    .flat_map(|feature| feature.iter())
    .find(|(known_name, _)| *known_name == name)
    .map(|&(_, rva)| rva)
    .unwrap_or_else(|| panic!("{} has no place {name}", known.version))
}

// (root, fragment) of every entry whose unwind info chains to another.
fn fragments(image: &Image, table: &FunctionTable) -> Vec<(u32, Entry)> {
    table
        .entries()
        .iter()
        .filter(|&&entry| FunctionTable::is_fragment(image, entry) == Some(true))
        .filter_map(|&entry| Some((table.root_of(image, entry.begin)?, entry)))
        .filter(|&(root, entry)| root != entry.begin)
        .collect()
}

fn body_at(
    image: &Image,
    table: &FunctionTable,
    fragments: &[(u32, Entry)],
    root: u32,
    reads_base: bool,
) -> Body {
    let own = table.holding(root);
    let leaf = own.is_none();
    let mut ranges: Vec<(u32, u32)> = match own {
        None => vec![(0, leaf_extent(image, table, root))],
        Some(entry) => {
            assert_eq!(entry.begin, root, "{root:#x} is inside another function");
            fragments
                .iter()
                .filter(|&&(fragment_root, _)| fragment_root == root)
                .map(|&(_, fragment)| fragment)
                .chain([entry])
                .map(|entry| (entry.begin - root, entry.len()))
                .collect()
        }
    };
    ranges.sort_unstable();
    let Masks {
        fields,
        based,
        data,
    } = masks(image, root, &ranges, reads_base);
    let digest = body::digest(image, root, &ranges, &fields, &based, &data)
        .expect("the ranges are readable");
    Body {
        leaf,
        ranges,
        fields,
        based,
        data,
        digest,
    }
}

// Each tick read as (offset in its function, displacement offset, instruction length), checked to point at the
// known tick counters.
fn tick_reads(
    image: &Image,
    known: &KnownBuild,
    roots: &[u32],
    bodies: &[Body],
) -> Vec<(u32, u8, u8)> {
    let function = index_of(TICK_READER, FUNCTIONS.len());
    let root = roots[function];
    TICK_READS
        .iter()
        .map(|&at| {
            let code: Vec<u8> = image
                .read_array(root + at, LONGEST_INSTRUCTION)
                .expect("the read is readable");
            let mut decoder =
                Decoder::with_ip(64, &code, u64::from(root + at), DecoderOptions::NONE);
            let instruction = decoder.decode();
            let constants = decoder.get_constant_offsets(&instruction);
            assert!(
                instruction.is_ip_rel_memory_operand(),
                "the tick read at {at:#x}"
            );
            assert_eq!(
                instruction.ip_rel_memory_address(),
                u64::from(known_rva(known, TICK_COUNTERS_KNOWN)),
                "the tick read at {at:#x}"
            );
            let len = instruction.len() as u32;
            assert!(inside(&bodies[function].ranges, at, len));
            (at, constants.displacement_offset() as u8, len as u8)
        })
        .collect()
}

#[test]
#[ignore = "reads the stored exes; run by `cargo xtask reference <folder>`"]
fn reference_is_what_the_reference_exe_gives() {
    let exe = stored()
        .iter()
        .find(|exe| exe.version == REFERENCE)
        .expect("the reference build is known");
    let known = KNOWN
        .iter()
        .find(|build| build.version == REFERENCE)
        .expect("the reference build is known");
    let generated = generate(&exe.image(), known);
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/game/discover/reference.rs");
    if std::env::var_os(WRITE_VARIABLE).is_some() {
        write_whole(&path, &generated);
    } else {
        let current = std::fs::read_to_string(&path).expect("reference.rs is readable");
        assert!(
            current == generated,
            "reference.rs is not what {REFERENCE}'s exe gives: run `cargo xtask reference <folder>`"
        );
    }
}

// A process killed right after a plain write can leave reference.rs at its full length but all zero bytes (the data
// never reached the disk). So the new text goes to a file beside it, is flushed, and only then replaces the old one.
fn write_whole(path: &Path, text: &str) {
    use std::io::Write;

    let fresh = path.with_extension("rs.new");
    let mut file = std::fs::File::create(&fresh).expect("the folder of reference.rs is writable");
    file.write_all(text.as_bytes())
        .expect("the new reference.rs is written");
    file.sync_all()
        .expect("the new reference.rs reaches the disk");
    drop(file);
    std::fs::rename(&fresh, path).expect("the new reference.rs replaces the old one");
}

#[cfg(test)]
mod tests;
