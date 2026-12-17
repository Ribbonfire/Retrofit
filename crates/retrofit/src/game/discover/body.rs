//! Checks a function's body against the reference build's.
//!
//! A match needs the same .pdata shape and the same FNV-1a 64 digest over the function's ranges. Before hashing, every
//! field that changes when the surrounding code moves is zeroed, every RVA into the function itself (a jump table's) is
//! replaced by its distance from the root, and every data table RVA by its distance from the first one. Equal bytes
//! outside those fields mean the same instructions, so the places inside the function and the struct offsets its
//! instructions use are the reference's too.

use super::model::Function;
use super::pdata::FunctionTable;
use crate::game::image::Image;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// Whether the function at `root` is `function` as the reference build has it.
pub fn matches(image: &Image, table: &FunctionTable, function: &Function, root: u32) -> bool {
    has_shape(image, table, function, root)
        && digest(
            image,
            root,
            function.ranges,
            function.fields,
            function.based,
            function.data,
        ) == Some(function.digest)
}

// A leaf has no .pdata entry; any other function has each of the reference's ranges as one of its own entries.
fn has_shape(image: &Image, table: &FunctionTable, function: &Function, root: u32) -> bool {
    if function.leaf {
        return table.holding(root).is_none();
    }
    function.ranges.iter().all(|&(offset, len)| {
        root.checked_add(offset).is_some_and(|begin| {
            table
                .holding(begin)
                .is_some_and(|entry| entry.begin == begin && entry.len() == len)
                && table.root_of(image, begin) == Some(root)
        })
    })
}

/// The digest of `ranges` from `root`, each of `fields` zeroed, each RVA at `based` replaced by its distance from
/// `root` and each RVA at `data` by its distance from the first of them; None when a range is not readable or a field
/// or RVA runs past its range's end.
pub fn digest(
    image: &Image,
    root: u32,
    ranges: &[(u32, u32)],
    fields: &[(u32, u8)],
    based: &[u32],
    data: &[u32],
) -> Option<u64> {
    let first_table = match data.first() {
        Some(&at) => image.read_at(root.checked_add(at)?)?,
        None => 0,
    };
    let from_origin =
        (based.iter().map(|&at| (at, root))).chain(data.iter().map(|&at| (at, first_table)));
    let mut state = FNV_OFFSET;
    for &(offset, len) in ranges {
        let mut bytes: Vec<u8> = image.read_array(root.checked_add(offset)?, len as usize)?;
        for &(at, width) in fields {
            if (offset..offset + len).contains(&at) {
                let start = (at - offset) as usize;
                bytes.get_mut(start..start + usize::from(width))?.fill(0);
            }
        }
        for (at, origin) in from_origin.clone() {
            if (offset..offset + len).contains(&at) {
                let start = (at - offset) as usize;
                let rva: &mut [u8; 4] = bytes.get_mut(start..start + 4)?.try_into().ok()?;
                *rva = u32::from_le_bytes(*rva).wrapping_sub(origin).to_le_bytes();
            }
        }
        state = fnv(state, &offset.to_le_bytes());
        state = fnv(state, &len.to_le_bytes());
        state = fnv(state, &bytes);
    }
    Some(state)
}

fn fnv(state: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(state, |state, &byte| {
        (state ^ u64::from(byte)).wrapping_mul(FNV_PRIME)
    })
}
