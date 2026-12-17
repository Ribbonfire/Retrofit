//! Piece uuids, built from the item's Workshop id and the piece's index in the item's list. Both are stored in the
//! uuid verbatim, so two pieces can never share one. Bytes are in the game's order, which is also the text order.
//!
//! Layout: "RFSK" in bytes 0-3, the index in byte 4, byte 5 zero, the id's top byte in byte 7 and its remaining seven
//! bytes in 9-15. Bytes 6 and 8 are `0x80`: version 8 (custom layout) and the RFC 4122 variant, so the text is a
//! valid uuid. An item's folder key ([`folder_uuid`]) uses the same layout with "RFSF" and no index.

pub use retrofit_modfiles::uuid::{from_text, text};

use crate::limits::PIECES;

const MARK: [u8; 4] = *b"RFSK";
const FOLDER_MARK: [u8; 4] = *b"RFSF";
const VERSION: u8 = 0x80;
const VARIANT: u8 = 0x80;

pub fn piece_uuid(item: u64, place: u8) -> [u8; 16] {
    debug_assert!(usize::from(place) < PIECES, "a place past the list's limit");
    made(MARK, item, place)
}

/// The uuid in the item folder's alias, `$CONTENT_<uuid>`.
pub fn folder_uuid(item: u64) -> [u8; 16] {
    made(FOLDER_MARK, item, 0)
}

fn made(mark: [u8; 4], item: u64, place: u8) -> [u8; 16] {
    let id = item.to_be_bytes();
    let mut uuid = [0; 16];
    uuid[..4].copy_from_slice(&mark);
    uuid[4] = place;
    uuid[6] = VERSION;
    uuid[7] = id[0];
    uuid[8] = VARIANT;
    uuid[9..].copy_from_slice(&id[1..]);
    uuid
}

#[cfg(test)]
mod tests {
    use super::*;

    // These uuids are saved in players' character files, so the layout must never change.
    #[test]
    fn every_byte_of_the_item_and_the_place_is_in_the_uuid() {
        assert_eq!(
            text(&piece_uuid(0x0102_0304_0506_0708, 3)),
            "5246534b-0300-8001-8002-030405060708"
        );
        assert_eq!(
            text(&piece_uuid(u64::MAX, (PIECES - 1) as u8)),
            format!("5246534b-{:02x}00-80ff-80ff-ffffffffffff", PIECES - 1)
        );
    }

    #[test]
    fn different_items_or_places_give_different_uuids() {
        let a = piece_uuid(3_848_801_747, 0);
        assert_ne!(a, piece_uuid(3_848_801_748, 0));
        assert_ne!(a, piece_uuid(3_848_801_747, 1));
        // The id's top byte and its low bytes sit on either side of the variant byte.
        assert_ne!(piece_uuid(1 << 56, 0), piece_uuid(1, 0));
    }

    #[test]
    fn an_items_folder_has_a_key_of_its_own_that_names_no_piece() {
        let key = folder_uuid(3_848_801_747);
        assert_eq!(text(&key), "52465346-0000-8000-8000-0000e5680dd3");
        assert_ne!(key, folder_uuid(3_848_801_748));
        assert_ne!(key, piece_uuid(3_848_801_747, 0));
    }

    #[test]
    fn the_text_is_a_version_8_uuid() {
        let uuid = piece_uuid(3_848_801_747, 2);
        assert_eq!(uuid[6] >> 4, 8);
        assert_eq!(uuid[8] >> 6, 0b10);
    }
}
