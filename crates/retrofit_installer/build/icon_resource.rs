//! The exe's icon, written as a compiled resource file.
//!
//! `assets/retrofit.ico` becomes a .res file that the linker takes as one more input, so neither a resource compiler
//! nor an extra crate is needed. Group 1 lists every image in the .ico, each an RT_ICON numbered from 1. The manifest
//! is not part of it: the linker embeds that itself (/MANIFEST:EMBED).
//!
//! The formats are described in Microsoft's "Icons" article (ICONDIR / GRPICONDIR) and "Resource File Formats"
//! (RESOURCEHEADER).

use std::path::Path;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
/// The group the window loads (`ui::icon`). Explorer shows the exe's first group, which is this one.
const GROUP: u16 = 1;
// MOVEABLE | DISCARDABLE, as rc.exe writes an icon; the group is PURE as well.
const ICON_FLAGS: u16 = 0x1010;
const GROUP_FLAGS: u16 = 0x1030;
const ICONDIR_SIZE: usize = 6;
const ICONDIRENTRY_SIZE: usize = 16;

struct Image<'a> {
    width: u8,
    height: u8,
    colours: u8,
    planes: u16,
    bits: u16,
    data: &'a [u8],
}

/// Writes `ico` as the resource file `res`. Panics, failing the build, when the .ico is not a well-formed icon file.
pub fn write(ico: &Path, res: &Path) {
    let file = std::fs::read(ico).unwrap_or_else(|error| panic!("{}: {error}", ico.display()));
    let images = images(&file).unwrap_or_else(|problem| panic!("{}: {problem}", ico.display()));
    let mut out = Vec::new();
    // A resource file starts with an empty entry, which marks it as a 32-bit resource file.
    resource(&mut out, 0, 0, 0, &[]);
    let mut group = Vec::new();
    group.extend_from_slice(&0u16.to_le_bytes());
    group.extend_from_slice(&1u16.to_le_bytes());
    group.extend_from_slice(&(images.len() as u16).to_le_bytes());
    for (index, image) in images.iter().enumerate() {
        let id = index as u16 + 1;
        resource(&mut out, RT_ICON, id, ICON_FLAGS, image.data);
        group.extend_from_slice(&[image.width, image.height, image.colours, 0]);
        group.extend_from_slice(&image.planes.to_le_bytes());
        group.extend_from_slice(&image.bits.to_le_bytes());
        group.extend_from_slice(&(image.data.len() as u32).to_le_bytes());
        group.extend_from_slice(&id.to_le_bytes());
    }
    resource(&mut out, RT_GROUP_ICON, GROUP, GROUP_FLAGS, &group);
    std::fs::write(res, out).unwrap_or_else(|error| panic!("{}: {error}", res.display()));
}

fn images(file: &[u8]) -> Result<Vec<Image<'_>>, String> {
    let u16_at = |at: usize| {
        file.get(at..at + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
    };
    let u32_at = |at: usize| {
        file.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    if u16_at(0) != Some(0) || u16_at(2) != Some(1) {
        return Err("not an icon file".to_owned());
    }
    let count = usize::from(u16_at(4).unwrap_or(0));
    if count == 0 {
        return Err("no images".to_owned());
    }
    (0..count)
        .map(|index| {
            let entry = ICONDIR_SIZE + index * ICONDIRENTRY_SIZE;
            let field = |offset: usize| file.get(entry + offset).copied();
            let (Some(width), Some(height), Some(colours)) = (field(0), field(1), field(2)) else {
                return Err(format!("image {index}: the directory is cut short"));
            };
            let (Some(planes), Some(bits), Some(size), Some(offset)) = (
                u16_at(entry + 4),
                u16_at(entry + 6),
                u32_at(entry + 8),
                u32_at(entry + 12),
            ) else {
                return Err(format!("image {index}: the directory is cut short"));
            };
            let data = file
                .get(offset..offset.saturating_add(size))
                .filter(|data| !data.is_empty())
                .ok_or_else(|| format!("image {index}: its bytes lie outside the file"))?;
            Ok(Image {
                width,
                height,
                colours,
                planes,
                bits,
                data,
            })
        })
        .collect()
}

// One RESOURCEHEADER with a numeric type and name, the data, and padding to the next DWORD.
fn resource(out: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
    const HEADER_SIZE: u32 = 32;
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&HEADER_SIZE.to_le_bytes());
    for ordinal in [kind, name] {
        out.extend_from_slice(&0xFFFFu16.to_le_bytes());
        out.extend_from_slice(&ordinal.to_le_bytes());
    }
    // Data version, memory flags, language (neutral), version, characteristics.
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(data);
    out.resize(out.len().next_multiple_of(4), 0);
}
