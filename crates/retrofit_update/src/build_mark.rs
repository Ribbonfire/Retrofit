//! A marker in each build's own bytes that records the Workshop item it is bound to and the keys it verifies with.
//!
//! Every flavour builds into the same target folder, so xtask reads the mark from the exact bytes it is about to sign
//! or pack and refuses a DLL that a different flavour left there (see `xtask/src/release.rs`). The loader and the core
//! both export the mark, which keeps the linker from dropping it.

use crate::verify::{self, KEY_BYTES, Keys, MOST_KEYS};
use crate::workshop;

/// The bytes every mark starts with.
pub const LABEL: [u8; 16] = *b"retrofit-build-1";
const ITEM_BYTES: usize = size_of::<u64>();
/// Mark length: the label, the item id (little-endian, 0 when unbound) and the key slots (zeroed when empty).
pub const BYTES: usize = LABEL.len() + ITEM_BYTES + MOST_KEYS * KEY_BYTES;

/// This build's mark.
pub const THIS: [u8; BYTES] = of(workshop::ITEM, &verify::CARRIED);

/// The mark of a build bound to `item` that verifies with `keys`.
pub const fn of(item: Option<u64>, keys: &Keys) -> [u8; BYTES] {
    let item = match item {
        Some(item) => item,
        None => 0,
    };
    let mut mark = [0; BYTES];
    write(&mut mark, 0, &LABEL);
    write(&mut mark, LABEL.len(), &item.to_le_bytes());
    let mut at = 0;
    while at < MOST_KEYS {
        if let Some(key) = &keys[at] {
            write(&mut mark, LABEL.len() + ITEM_BYTES + at * KEY_BYTES, key);
        }
        at += 1;
    }
    mark
}

const fn write(mark: &mut [u8; BYTES], from: usize, bytes: &[u8]) {
    let mut at = 0;
    while at < bytes.len() {
        mark[from + at] = bytes[at];
        at += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_holds_the_label_the_item_and_both_keys_in_their_places() {
        let (first, backup) = ([0x11; KEY_BYTES], [0x22; KEY_BYTES]);
        let whole = of(Some(0x0102_0304_0506_0708), &[Some(first), Some(backup)]);
        assert_eq!(&whole[..16], b"retrofit-build-1");
        assert_eq!(whole[16..24], [8, 7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(whole[24..56], first);
        assert_eq!(whole[56..], backup);
        assert_eq!(of(None, &[None, None])[16..], [0; BYTES - 16]);
    }
}
