//! Reads a texture's dimensions from its header.
//!
//! A few bytes of a compressed image can decode to gigabytes, and the game's image loader trusts a file's contents
//! rather than its extension. So a texture must be the format its extension says, a single 2D image, at most
//! `TEXTURE_SIDE` pixels on each side.

use crate::limits::TEXTURE_SIDE;
use crate::png;

/// Enough for a DDS header plus the optional DX10 extension header.
pub const HEADER_BYTES: usize = 148;

const TGA_HEADER: usize = 18;
/// Uncompressed and RLE images, true-colour and greyscale. Colour-mapped (palette) types are excluded.
const TGA_KINDS: [u8; 4] = [2, 3, 10, 11];
const TGA_DEPTHS: [u8; 4] = [8, 16, 24, 32];
const DDS_HEADER: usize = 128;
const DDS_SIZE: u32 = 124;
/// Cube map flags: in the DDS header's `caps2`, and in the DX10 header's `miscFlag`.
const DDS_CUBE: u32 = 0x200;
const DX10_CUBE: u32 = 0x4;

/// Width and height of the texture `name`, whose file starts with `header`. The format is chosen by extension.
pub fn size(name: &str, header: &[u8]) -> Result<(u32, u32), String> {
    let kind = name.rsplit('.').next().unwrap_or_default();
    let (width, height) = match kind.to_ascii_lowercase().as_str() {
        "png" => png::size(header)?,
        "dds" => dds(header)?,
        _ => tga(header).ok_or("it is no TGA file, or one with a palette")?,
    };
    if [width, height]
        .iter()
        .all(|side| (1..=TEXTURE_SIDE).contains(side))
    {
        Ok((width, height))
    } else {
        Err(format!(
            "it is {width}x{height}; a texture's side is 1 to {TEXTURE_SIDE} pixels"
        ))
    }
}

fn tga(header: &[u8]) -> Option<(u32, u32)> {
    let header = header.get(..TGA_HEADER)?;
    // TGA has no signature. Requiring no colour map, a known image type and a known depth rules out other formats.
    if header[1] != 0 || !TGA_KINDS.contains(&header[2]) || !TGA_DEPTHS.contains(&header[16]) {
        return None;
    }
    let side = |at: usize| u32::from(u16::from_le_bytes([header[at], header[at + 1]]));
    Some((side(12), side(14)))
}

fn dds(header: &[u8]) -> Result<(u32, u32), &'static str> {
    const NO_DDS: &str = "it is no DDS file";
    let word = |at: usize| {
        let bytes = header.get(at..at + 4)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    if !header.starts_with(b"DDS ") || header.len() < DDS_HEADER || word(4) != Some(DDS_SIZE) {
        return Err(NO_DDS);
    }
    let (pictures, misc) = if &header[84..88] == b"DX10" {
        (word(140), word(136))
    } else {
        (Some(1), Some(0))
    };
    let (Some(height), Some(width), Some(depth), Some(caps), Some(pictures), Some(misc)) =
        (word(12), word(16), word(24), word(112), pictures, misc)
    else {
        return Err(NO_DDS);
    };
    if depth > 1 || pictures > 1 || caps & DDS_CUBE != 0 || misc & DX10_CUBE != 0 {
        return Err("it holds more than one picture");
    }
    Ok((width, height))
}

#[cfg(test)]
pub fn tga_header(width: u16, height: u16) -> Vec<u8> {
    let mut header = vec![0; TGA_HEADER];
    header[2] = 2;
    header[12..14].copy_from_slice(&width.to_le_bytes());
    header[14..16].copy_from_slice(&height.to_le_bytes());
    header[16] = 32;
    header
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: u16 = TEXTURE_SIDE as u16;

    fn dds_header(width: u32, height: u32) -> Vec<u8> {
        let mut header = vec![0; HEADER_BYTES];
        header[..4].copy_from_slice(b"DDS ");
        for (at, word) in [(4, DDS_SIZE), (12, height), (16, width), (140, 1)] {
            header[at..at + 4].copy_from_slice(&word.to_le_bytes());
        }
        header
    }

    fn with(mut header: Vec<u8>, at: usize, bytes: &[u8]) -> Vec<u8> {
        header[at..at + bytes.len()].copy_from_slice(bytes);
        header
    }

    #[test]
    fn each_kinds_header_gives_its_sides() {
        assert_eq!(size("tex/a.tga", &tga_header(1024, 512)), Ok((1024, 512)));
        assert_eq!(size("a.PNG", &png::header(64, 32)), Ok((64, 32)));
        assert_eq!(size("a.DDS", &dds_header(256, 128)), Ok((256, 128)));
        let old = &dds_header(256, 128)[..DDS_HEADER];
        assert_eq!(size("a.dds", old), Ok((256, 128)));
        let dx10 = with(dds_header(8, 8), 84, b"DX10");
        assert_eq!(size("a.dds", &dx10), Ok((8, 8)));
        for kind in TGA_KINDS {
            assert!(size("a.tga", &with(tga_header(8, 8), 2, &[kind])).is_ok());
        }
    }

    #[test]
    fn a_file_that_is_not_what_its_name_says_is_refused() {
        let dx10 = with(dds_header(8, 8), 84, b"DX10");
        for (name, header) in [
            ("a.png", tga_header(8, 8)),
            ("a.png", dds_header(8, 8)),
            ("a.dds", png::header(8, 8)),
            ("a.dds", with(dds_header(8, 8), 0, b"DDX ")),
            ("a.dds", with(dds_header(8, 8), 4, &[0])),
            ("a.dds", dds_header(8, 8)[..DDS_HEADER - 1].to_vec()),
            ("a.dds", dx10[..DDS_HEADER].to_vec()),
            ("a.tga", png::header(8, 8)),
            ("a.tga", dds_header(8, 8)),
            ("a.tga", b"BM\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0".to_vec()),
            ("a.tga", tga_header(8, 8)[..TGA_HEADER - 1].to_vec()),
            ("a.tga", with(tga_header(8, 8), 1, &[1])),
            ("a.tga", with(tga_header(8, 8), 2, &[1])),
            ("a.tga", with(tga_header(8, 8), 16, &[15])),
            ("a.tga", Vec::new()),
        ] {
            assert!(size(name, &header).is_err(), "{name} {header:?}");
        }
    }

    #[test]
    fn a_side_past_the_limit_and_one_of_nothing_are_refused() {
        assert_eq!(
            size("a.tga", &tga_header(SIDE, SIDE)),
            Ok((TEXTURE_SIDE, TEXTURE_SIDE))
        );
        for (width, height) in [(SIDE + 1, 8), (8, SIDE + 1), (0, 8), (8, 0)] {
            assert_eq!(
                size("a.tga", &tga_header(width, height)),
                Err(format!(
                    "it is {width}x{height}; a texture's side is 1 to 4096 pixels"
                ))
            );
        }
        assert!(size("a.png", &png::header(30_000, 30_000)).is_err());
    }

    #[test]
    fn a_dds_of_more_than_one_picture_is_refused() {
        let deep = with(dds_header(8, 8), 24, &[2]);
        let many = with(with(dds_header(8, 8), 84, b"DX10"), 140, &[2]);
        let cube = with(dds_header(8, 8), 113, &[2]);
        let new_cube = with(with(dds_header(8, 8), 84, b"DX10"), 136, &[4]);
        for header in [deep, many, cube, new_cube] {
            assert_eq!(
                size("a.dds", &header),
                Err("it holds more than one picture".to_owned())
            );
        }
        assert!(size("a.dds", &with(dds_header(8, 8), 24, &[1])).is_ok());
    }
}
