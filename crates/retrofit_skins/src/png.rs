//! Reads an icon's size from its PNG header, so a `.png` that is not a PNG, or an icon of the wrong size, is refused
//! before the game's image loader sees it.

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
/// The signature, the first chunk's length and type, then width and height.
pub const HEADER_BYTES: usize = 24;

/// Width and height in pixels.
pub fn size(header: &[u8]) -> Result<(u32, u32), &'static str> {
    if header.len() < HEADER_BYTES || header[..8] != SIGNATURE {
        return Err("it is no PNG file");
    }
    if &header[12..16] != b"IHDR" {
        return Err("it is no PNG file");
    }
    let word = |at: usize| {
        u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
    };
    Ok((word(16), word(20)))
}

#[cfg(test)]
pub fn header(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = SIGNATURE.to_vec();
    bytes.extend_from_slice(&13_u32.to_be_bytes());
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_png_header_gives_its_size() {
        assert_eq!(size(&header(128, 96)), Ok((128, 96)));
    }

    #[test]
    fn anything_else_is_no_png() {
        let mut wrong_chunk = header(128, 128);
        wrong_chunk[12..16].copy_from_slice(b"IDAT");
        for bytes in [
            Vec::new(),
            header(128, 128)[..HEADER_BYTES - 1].to_vec(),
            b"GIF89a\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0".to_vec(),
            wrong_chunk,
        ] {
            assert_eq!(size(&bytes), Err("it is no PNG file"), "{bytes:?}");
        }
    }
}
