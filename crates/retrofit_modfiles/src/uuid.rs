//! Uuids as text, in the game's byte order.

/// Formats a uuid the way the game writes it in text (an icon's file name, for one): lowercase hex in byte order,
/// with dashes after bytes 4, 6, 8 and 10.
pub fn text(uuid: &[u8; 16]) -> String {
    uuid.iter()
        .enumerate()
        .map(|(at, byte)| {
            let dash = if matches!(at, 4 | 6 | 8 | 10) {
                "-"
            } else {
                ""
            };
            format!("{dash}{byte:02x}")
        })
        .collect()
}

/// Parses the form [`text`] writes. Anything else is `None`.
pub fn from_text(text: &[u8]) -> Option<[u8; 16]> {
    let digits: Vec<u8> = text.iter().copied().filter(|&byte| byte != b'-').collect();
    let dashes_in_place = text.len() == 36 && [8, 13, 18, 23].iter().all(|&at| text[at] == b'-');
    if !dashes_in_place || digits.len() != 32 || !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut uuid = [0; 16];
    for (byte, pair) in uuid.iter_mut().zip(digits.chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(uuid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_uuid_read_back_from_its_text_is_itself() {
        let uuid: [u8; 16] = std::array::from_fn(|at| u8::try_from(at * 15 + 7).expect("a byte"));
        let written = text(&uuid);
        assert_eq!(from_text(written.as_bytes()), Some(uuid));
        for bad in [
            &written.as_bytes()[..35],
            b"7d440bf2d-4e9-4556-a4e6-5122e5b2ed68",
            b"7d440bf2-d4e9-4556-a4e6-5122e5b2ed6g",
            b"7d440bf2-d4e9-4556-a4e6-5122e5b2ed68_",
            b"7d440bf2-d4e9-4556-a4e6+5122e5b2ed68",
            b"+d440bf2-d4e9-4556-a4e6-5122e5b2ed68",
            b"",
        ] {
            assert_eq!(from_text(bad), None, "{}", String::from_utf8_lossy(bad));
        }
    }

    #[test]
    fn a_uuid_is_written_in_its_byte_order_with_four_dashes() {
        let uuid: [u8; 16] = std::array::from_fn(|at| u8::try_from(at * 17).expect("a byte"));
        assert_eq!(text(&uuid), "00112233-4455-6677-8899-aabbccddeeff");
    }
}
