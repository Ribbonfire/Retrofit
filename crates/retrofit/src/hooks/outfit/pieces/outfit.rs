//! The Santa outfit. Retrofit shipped it built in until 0.5.9; it is now a Workshop skin item of its own. Its pieces
//! keep the tags they had then, so a 0.5.9 player still sees them on whoever wears them, a character saved with them
//! still wears them, and they take up none of the id space of a block (`wire`).

/// The outfit's Workshop item. Only this item has the tags; if another had them, a tag could dress its wearer in the
/// wrong item.
pub const ITEM: u64 = 3_852_318_814;

/// The outfit's pieces with a tag of their own, first in its list: hat, hair, dress, gloves, boots, tights.
pub const PIECES: u8 = 6;

/// The tag number of the outfit's piece at `place`, or `None` past the pieces 0.5.9 knows.
pub fn tag(place: u8) -> Option<u16> {
    (place < PIECES).then(|| u16::from(place))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_past_the_first_six_has_no_tag_of_its_own() {
        assert_eq!(tag(0), Some(0));
        assert_eq!(tag(5), Some(5));
        assert_eq!(tag(6), None);
    }
}
