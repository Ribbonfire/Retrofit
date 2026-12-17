//! Reads which characters a font file can draw from its `cmap` table (OpenType 1.9, formats 4 and 12): those mapped to
//! a glyph other than 0, the missing-glyph box. MyGUI ends up with the same set, since FreeType reads the same table.

/// The characters a font covers, as sorted inclusive ranges that neither touch nor overlap.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Coverage(Vec<(u32, u32)>);

impl Coverage {
    pub fn draws(&self, ch: char) -> bool {
        let code = u32::from(ch);
        let after = self.0.partition_point(|&(first, _)| first <= code);
        after
            .checked_sub(1)
            .and_then(|at| self.0.get(at))
            .is_some_and(|&(_, last)| code <= last)
    }

    /// Sorts `codes` and merges touching or overlapping ranges.
    pub(super) fn from_codes(mut codes: Vec<(u32, u32)>) -> Self {
        codes.sort_unstable();
        let mut ranges: Vec<(u32, u32)> = Vec::new();
        for (first, last) in codes {
            match ranges.last_mut() {
                Some((_, end)) if first <= end.saturating_add(1) => *end = (*end).max(last),
                _ => ranges.push((first, last)),
            }
        }
        Self(ranges)
    }
}

/// The size in bytes of a font file's table directory, from its first 12 bytes; `None` for a font collection.
pub fn directory_length(header: &[u8]) -> Option<usize> {
    if header.get(..4)? == b"ttcf" {
        return None;
    }
    Some(12 + 16 * usize::from(u16_at(header, 4)?))
}

/// The offset and length of the `cmap` table, from the table directory.
pub fn table(directory: &[u8]) -> Option<(u32, u32)> {
    let count = usize::from(u16_at(directory, 4)?);
    (0..count)
        .map(|index| 12 + 16 * index)
        .find(|&at| directory.get(at..at + 4) == Some(b"cmap"))
        .and_then(|at| Some((u32_at(directory, at + 8)?, u32_at(directory, at + 12)?)))
}

/// The coverage of the `cmap` table, from its full Unicode subtable if present, else from its BMP subtable.
pub fn coverage(cmap: &[u8]) -> Option<Coverage> {
    let count = usize::from(u16_at(cmap, 2)?);
    let subtables: Vec<(u16, u16, usize)> = (0..count)
        .filter_map(|index| {
            let at = 4 + 8 * index;
            let offset = usize::try_from(u32_at(cmap, at + 4)?).ok()?;
            Some((u16_at(cmap, at)?, u16_at(cmap, at + 2)?, offset))
        })
        .collect();
    let subtable = |format: u16, encodings: &[(u16, u16)]| {
        subtables
            .iter()
            .filter(|(platform, encoding, _)| encodings.contains(&(*platform, *encoding)))
            .map(|&(_, _, offset)| offset)
            .find(|&offset| u16_at(cmap, offset) == Some(format))
            .and_then(|offset| cmap.get(offset..))
    };
    if let Some(full) = subtable(12, &[(3, 10), (0, 4), (0, 6)]) {
        return segmented_coverage(full);
    }
    basic_plane(subtable(4, &[(3, 1), (0, 3), (0, 2), (0, 1), (0, 0)])?)
}

/// Format 12: groups of consecutive characters mapped to consecutive glyphs.
fn segmented_coverage(subtable: &[u8]) -> Option<Coverage> {
    let count = usize::try_from(u32_at(subtable, 12)?).ok()?;
    let mut codes = Vec::new();
    for index in 0..count {
        let at = index.checked_mul(12)?.checked_add(16)?;
        let first = u32_at(subtable, at)?;
        let last = u32_at(subtable, at.checked_add(4)?)?;
        let glyph = u32_at(subtable, at.checked_add(8)?)?;
        // A group that starts at glyph 0 maps its first character to the box.
        let first = if glyph == 0 {
            first.checked_add(1)?
        } else {
            first
        };
        if first <= last {
            codes.push((first, last));
        }
    }
    Some(Coverage::from_codes(codes))
}

/// Format 4: BMP segments, each mapping characters to glyphs by a delta or through a glyph array.
fn basic_plane(subtable: &[u8]) -> Option<Coverage> {
    let segments = usize::from(u16_at(subtable, 6)?) / 2;
    let ends = 14;
    let starts = ends + 2 * segments + 2;
    let deltas = starts + 2 * segments;
    let offsets = deltas + 2 * segments;
    let mut codes = Vec::new();
    for segment in 0..segments {
        let first = u16_at(subtable, starts + 2 * segment)?;
        let last = u16_at(subtable, ends + 2 * segment)?;
        let delta = u16_at(subtable, deltas + 2 * segment)?;
        let offset_at = offsets + 2 * segment;
        let offset = usize::from(u16_at(subtable, offset_at)?);
        for code in first..=last {
            if code == u16::MAX {
                continue;
            }
            let glyph = if offset == 0 {
                code.wrapping_add(delta)
            } else {
                let at = offset_at + offset + 2 * usize::from(code - first);
                match u16_at(subtable, at) {
                    Some(0) | None => 0,
                    Some(glyph) => glyph.wrapping_add(delta),
                }
            };
            if glyph != 0 {
                codes.push((u32::from(code), u32::from(code)));
            }
        }
    }
    Some(Coverage::from_codes(codes))
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes(bytes.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cmap table holding the single `subtable`, for Windows platform encoding `encoding`.
    fn cmap_with(encoding: u16, subtable: &[u8]) -> Vec<u8> {
        let mut table = vec![0, 0, 0, 1, 0, 3];
        table.extend(encoding.to_be_bytes());
        table.extend(12u32.to_be_bytes());
        table.extend(subtable);
        table
    }

    fn words(values: &[u16]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_be_bytes())
            .collect()
    }

    /// A format 4 subtable of `segments` (first, last, delta, range offset) followed by the glyph array.
    fn format_4(segments: &[(u16, u16, u16, u16)], glyphs: &[u16]) -> Vec<u8> {
        let count = segments.len() as u16;
        let mut all = vec![4, 0, 0, count * 2, 0, 0, 0];
        all.extend(segments.iter().map(|segment| segment.1));
        all.push(0);
        all.extend(segments.iter().map(|segment| segment.0));
        all.extend(segments.iter().map(|segment| segment.2));
        all.extend(segments.iter().map(|segment| segment.3));
        all.extend(glyphs);
        words(&all)
    }

    #[test]
    fn a_basic_plane_table_draws_what_maps_to_a_glyph_other_than_the_box() {
        // 'A'..='C' by delta, with 'B' landing on glyph 0; 'a'..='c' through the glyph array, with 'b' mapped to 0.
        let table = cmap_with(
            1,
            &format_4(
                &[
                    (0x41, 0x43, 0u16.wrapping_sub(0x42), 0),
                    (0x61, 0x63, 0, 4),
                    (0xffff, 0xffff, 1, 0),
                ],
                &[7, 0, 9],
            ),
        );
        let drawn = coverage(&table).expect("a format 4 table");
        assert_eq!(
            drawn,
            Coverage(vec![(0x41, 0x41), (0x43, 0x43), (0x61, 0x61), (0x63, 0x63)])
        );
        assert!(drawn.draws('A') && !drawn.draws('B') && drawn.draws('C'));
        assert!(drawn.draws('a') && !drawn.draws('b') && drawn.draws('c'));
        assert!(!drawn.draws('@') && !drawn.draws('D') && !drawn.draws('\u{ffff}'));
    }

    #[test]
    fn a_full_table_is_taken_over_a_basic_plane_one_and_its_groups_joined() {
        let mut groups = words(&[12, 0]);
        for value in [0u32, 0, 4] {
            groups.extend(value.to_be_bytes());
        }
        // 'A'..'B' and 'C'..'D', which touch; an emoji group starting at glyph 0; a group whose end precedes its start.
        for (first, last, glyph) in [
            (0x43u32, 0x44u32, 5u32),
            (0x41, 0x42, 3),
            (0x1f600, 0x1f602, 0),
            (0x70, 0x6f, 1),
        ] {
            for value in [first, last, glyph] {
                groups.extend(value.to_be_bytes());
            }
        }
        let mut table = words(&[0, 2, 3, 1]);
        table.extend(20u32.to_be_bytes());
        table.extend(words(&[3, 10]));
        table.extend(24u32.to_be_bytes());
        table.extend(words(&[4, 0]));
        table.extend(&groups);
        let drawn = coverage(&table).expect("a format 12 table");
        assert_eq!(drawn, Coverage(vec![(0x41, 0x44), (0x1f601, 0x1f602)]));
        assert!(!drawn.draws('\u{1f600}') && drawn.draws('\u{1f602}'));
    }

    #[test]
    fn a_table_cut_short_or_with_no_unicode_subtable_covers_nothing_known() {
        let whole = cmap_with(1, &format_4(&[(0x41, 0x42, 0, 0)], &[]));
        for length in 0..whole.len() {
            assert!(coverage(&whole[..length]).is_none(), "{length} bytes");
        }
        assert!(coverage(&whole).is_some());
        assert!(
            coverage(&cmap_with(0, &format_4(&[(0x41, 0x42, 0, 0)], &[]))).is_none(),
            "a symbol font"
        );
    }

    #[test]
    fn the_cmap_table_is_found_in_the_directory_and_a_collection_has_none() {
        let mut directory = words(&[0, 1, 2, 0, 0, 0]);
        for (tag, offset, length) in [(b"glyf", 1u32, 2u32), (b"cmap", 300, 40)] {
            directory.extend(tag);
            directory.extend(0u32.to_be_bytes());
            directory.extend(offset.to_be_bytes());
            directory.extend(length.to_be_bytes());
        }
        assert_eq!(directory_length(&directory[..12]), Some(44));
        assert_eq!(table(&directory), Some((300, 40)));
        assert_eq!(table(&directory[..28]), None);
        assert_eq!(directory_length(b"ttcf\0\x01\0\0\0\0\0\x02"), None);
        assert_eq!(directory_length(b"\0\x01\0"), None);
    }
}
