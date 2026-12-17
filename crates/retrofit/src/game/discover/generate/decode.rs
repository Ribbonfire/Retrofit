//! Decodes the reference functions' code to find where a leaf ends and what its digest leaves out.

use std::ops::Range;

use iced_x86::{ConstantOffsets, Decoder, DecoderOptions, FlowControl, Instruction, OpKind};

use crate::game::discover::pdata::FunctionTable;
use crate::game::image::Image;

// A leaf is decoded from its root this far at most; the longest in the table is 0x62 bytes (PlayState's vf13).
const LEAF_WINDOW: usize = 0x1000;

/// What a body's digest masks: the fields it zeroes, the RVAs it hashes from the root and those it hashes from the
/// first data table's.
#[derive(Debug, Default, PartialEq)]
pub struct Masks {
    pub fields: Vec<(u32, u8)>,
    pub based: Vec<u32>,
    pub data: Vec<u32>,
}

// A leaf runs to the first `ret` or unconditional jump that no earlier branch jumps past, so a leaf with two returns,
// or one that is a lone tail jump, is taken whole. The jump that ends a leaf is not followed: the options page's row
// push ends in `ret; jmp <its grow path>`. An earlier tail jump (to the start of a function .pdata lists) does not
// extend the leaf to its target either: PlayState's lifted handler ends in `jmp <the script callback>; ret`.
pub fn leaf_extent(image: &Image, table: &FunctionTable, root: u32) -> u32 {
    let section = image
        .sections()
        .and_then(|sections| {
            sections
                .into_iter()
                .find(|section| section.is_readable() && section.contains(root, 1))
        })
        .expect("the leaf lies in a readable section");
    // Up to the section's end when the leaf lies closer to it than the window.
    let window = LEAF_WINDOW
        .min((u64::from(section.rva) + u64::from(section.size) - u64::from(root)) as usize);
    let code: Vec<u8> = image
        .read_array(root, window)
        .expect("the leaf is readable");
    let mut decoder = Decoder::with_ip(64, &code, u64::from(root), DecoderOptions::NONE);
    let mut reach = u64::from(root);
    let mut instruction = Instruction::default();
    while decoder.can_decode() {
        decoder.decode_out(&mut instruction);
        assert!(!instruction.is_invalid(), "{root:#x}: undecodable leaf");
        let end = instruction.next_ip();
        let flow = instruction.flow_control();
        if matches!(
            flow,
            FlowControl::Return | FlowControl::UnconditionalBranch | FlowControl::IndirectBranch
        ) && reach < end
        {
            return u32::try_from(end - u64::from(root)).expect("inside the window");
        }
        if matches!(
            flow,
            FlowControl::UnconditionalBranch | FlowControl::ConditionalBranch
        ) && is_near_branch(&instruction)
        {
            let target = instruction.near_branch_target();
            let tail = flow == FlowControl::UnconditionalBranch
                && u32::try_from(target).is_ok_and(|target| {
                    table
                        .holding(target)
                        .is_some_and(|entry| entry.begin == target)
                });
            if !tail {
                reach = reach.max(target);
            }
        }
    }
    panic!("{root:#x}: no end within {window:#x} bytes");
}

// (offset from the root, width) of every RIP-relative displacement in the ranges and of every rel32 branch target that
// leaves them: the bytes that change when the code around the function moves. A branch inside the function keeps its
// target in the digest, so a retargeted one is still caught.
//
// A RIP-relative reference to the image base (`__ImageBase`, to which a switch adds the RVAs from its jump table) is
// refused unless the spec lists the function in `READS_IMAGE_BASE`. Such a function's jump table lies inside its
// range, after the `[base + index*4 + table]` read that indexes it, and runs to the range's end. Decoding stops at the
// table; the read's displacement and every entry (each an RVA inside the function) are hashed as their distance from
// the root (`based`), so the function may move whole. A data table lies outside the code: each `[base + index + table]`
// read of one is hashed as its distance from the first such table (`data`).
pub fn masks(image: &Image, root: u32, ranges: &[(u32, u32)], reads_base: bool) -> Masks {
    let mut masks = Masks::default();
    for &(offset, len) in ranges {
        let start = root + offset;
        let code: Vec<u8> = image
            .read_array(start, len as usize)
            .expect("the range is readable");
        let range = u64::from(start)..u64::from(start) + u64::from(len);
        let mut decoder = Decoder::with_ip(64, &code, range.start, DecoderOptions::NONE);
        let mut instruction = Instruction::default();
        let mut table: Option<u64> = None;
        while decoder.can_decode() && table.is_none_or(|table| decoder.ip() < table) {
            decoder.decode_out(&mut instruction);
            assert!(
                !instruction.is_invalid(),
                "{root:#x}: undecodable at {:#x}",
                instruction.ip()
            );
            let at = u32::try_from(instruction.ip()).expect("an RVA") - root;
            let constants: ConstantOffsets = decoder.get_constant_offsets(&instruction);
            if reads_base
                && instruction.memory_index_scale() == 4
                && !instruction.is_ip_rel_memory_operand()
                && range.contains(&instruction.memory_displacement64())
            {
                let read = instruction.memory_displacement64();
                assert!(
                    read >= instruction.next_ip() && constants.displacement_size() == 4,
                    "{root:#x}: the table read at {:#x} is not a disp32 before its table",
                    instruction.ip()
                );
                masks
                    .based
                    .push(at + constants.displacement_offset() as u32);
                table = Some(table.map_or(read, |table| table.min(read)));
            }
            if reads_base
                && constants.displacement_size() == 4
                && !instruction.is_ip_rel_memory_operand()
                && in_data(image, instruction.memory_displacement64())
            {
                masks.data.push(at + constants.displacement_offset() as u32);
            }
            if instruction.is_ip_rel_memory_operand() && constants.has_displacement() {
                assert!(
                    reads_base || instruction.ip_rel_memory_address() != 0,
                    "{root:#x}: the image base is read at {:#x}",
                    instruction.ip()
                );
                masks.fields.push((
                    at + constants.displacement_offset() as u32,
                    constants.displacement_size() as u8,
                ));
            }
            if is_branch(&instruction) && constants.immediate_size() == 4 {
                let target = instruction
                    .near_branch_target()
                    .wrapping_sub(u64::from(root));
                let stays = u32::try_from(target).is_ok_and(|target| inside(ranges, target, 0));
                if !stays {
                    masks
                        .fields
                        .push((at + constants.immediate_offset() as u32, 4));
                }
            }
        }
        if let Some(table) = table {
            masks.based.extend(table_entries(
                &code,
                root,
                ranges,
                &range,
                table,
                decoder.ip(),
            ));
        }
    }
    masks
}

// The offsets from the root of a jump table's entries: from `table`, where decoding stopped at `stopped`, to the end
// of `range`, each an RVA inside the function.
fn table_entries(
    code: &[u8],
    root: u32,
    ranges: &[(u32, u32)],
    range: &Range<u64>,
    table: u64,
    stopped: u64,
) -> Vec<u32> {
    assert_eq!(
        stopped, table,
        "{root:#x}: an instruction runs into the jump table at {table:#x}"
    );
    assert_eq!(
        (range.end - table) % 4,
        0,
        "{root:#x}: the jump table at {table:#x} does not end with its range"
    );
    (table..range.end)
        .step_by(4)
        .map(|entry| {
            let from = (entry - range.start) as usize;
            let bytes: [u8; 4] = code[from..from + 4].try_into().expect("four bytes");
            let rva = u32::from_le_bytes(bytes);
            assert!(
                inside(ranges, rva.wrapping_sub(root), 0),
                "{root:#x}: the jump table entry at {entry:#x} leads to {rva:#x}, outside the function"
            );
            u32::try_from(entry).expect("an RVA") - root
        })
        .collect()
}

fn in_data(image: &Image, displacement: u64) -> bool {
    u32::try_from(displacement).is_ok_and(|rva| {
        [".rdata", ".data"]
            .iter()
            .filter_map(|name| image.section(name))
            .any(|section| section.contains(rva, 1))
    })
}

fn is_branch(instruction: &Instruction) -> bool {
    matches!(
        instruction.flow_control(),
        FlowControl::Call | FlowControl::UnconditionalBranch | FlowControl::ConditionalBranch
    ) && is_near_branch(instruction)
}

fn is_near_branch(instruction: &Instruction) -> bool {
    matches!(
        instruction.op0_kind(),
        OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64
    )
}

/// Whether `len` bytes from `offset` lie inside one range (with `len` 0, the byte at `offset` does).
pub fn inside(ranges: &[(u32, u32)], offset: u32, len: u32) -> bool {
    ranges
        .iter()
        .any(|&(start, size)| start <= offset && offset + len.max(1) <= start + size)
}
