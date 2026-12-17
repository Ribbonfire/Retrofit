use super::*;

/// The `most` limit every test passes to `units`.
const MOST_UNITS: usize = 16;

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// The first 32 bytes of a UString, laid out as MSVC lays out a `std::basic_string<u16>`.
#[repr(C)]
struct FakeString {
    head: [u8; 16],
    length: usize,
    room: usize,
}

fn fake_inline(text: &str) -> FakeString {
    let units = utf16(text);
    let mut head = [0; 16];
    for (at, unit) in units.iter().enumerate() {
        head[at * 2..at * 2 + 2].copy_from_slice(&unit.to_le_bytes());
    }
    FakeString {
        head,
        length: units.len(),
        room: INLINE_UNITS - 1,
    }
}

fn fake_far(units: &[u16]) -> FakeString {
    let mut head = [0; 16];
    head[..8].copy_from_slice(&(units.as_ptr() as usize).to_le_bytes());
    FakeString {
        head,
        length: units.len(),
        room: units.len().max(INLINE_UNITS),
    }
}

fn read_fake(fake: &FakeString) -> Option<Vec<u16>> {
    // SAFETY: a FakeString has the layout of a UString's head, and the units it points at, if any, outlive the call.
    unsafe { units(std::ptr::from_ref(fake).cast(), MOST_UNITS) }
}

#[test]
fn the_text_is_read_in_place_up_to_seven_units_and_through_its_pointer_past_them() {
    assert_eq!(read_fake(&fake_inline("128")), Some(utf16("128")));
    assert_eq!(read_fake(&fake_inline("")), Some(Vec::new()));
    assert_eq!(read_fake(&fake_inline("1234567")), Some(utf16("1234567")));
    let far = utf16("   60   ");
    assert_eq!(read_fake(&fake_far(&far)), Some(far.clone()));
}

#[test]
fn a_length_past_the_room_or_the_most_read_is_no_text() {
    let mut broken = fake_inline("12");
    broken.length = INLINE_UNITS;
    assert_eq!(read_fake(&broken), None, "longer than its room");
    let long = utf16(&"1".repeat(MOST_UNITS + 1));
    assert_eq!(read_fake(&fake_far(&long)), None);
    let most = utf16(&"1".repeat(MOST_UNITS));
    assert_eq!(read_fake(&fake_far(&most)), Some(most.clone()));
}

#[test]
fn a_short_text_in_a_grown_string_is_read_through_its_pointer() {
    // Typing eight units and deleting six leaves two, but MSVC keeps the grown capacity and the heap buffer.
    let units = utf16("60");
    for room in [INLINE_UNITS, 15] {
        let mut grown = fake_far(&units);
        grown.room = room;
        assert_eq!(read_fake(&grown), Some(units.clone()), "room {room}");
    }
}
