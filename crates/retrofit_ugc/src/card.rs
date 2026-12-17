//! Text for a Workshop item's card in the MODS panel: the formatted dates, size, subscribers and rating, and the
//! description as plain lines.
//!
//! Workshop descriptions are written in Steam's BBCode (`[b]`, `[url=...]`, `[list][*]`). The card has one font and
//! no links, so the tags are dropped and the text is wrapped to the lines the card has room for.

use crate::item::Item;

/// Shown for a statistic Steam returned no value for.
pub const NONE: &str = "-";

/// The UTC date of a Unix time, as `2026-12-03`.
pub fn date(unix: u32) -> String {
    let (year, month, day) = civil(i64::from(unix) / 86_400);
    format!("{year:04}-{month:02}-{day:02}")
}

/// A file size the way Windows shows it: bytes below 1 KB, otherwise KB, MB or GB (powers of 1024) to one decimal,
/// rounded down.
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 3] = ["KB", "MB", "GB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut unit = 0;
    let mut scale: u64 = 1024;
    while unit + 1 < UNITS.len() && bytes >= scale * 1024 {
        scale *= 1024;
        unit += 1;
    }
    let tenths = u128::from(bytes) * 10 / u128::from(scale);
    format!("{}.{} {}", tenths / 10, tenths % 10, UNITS[unit])
}

/// A count with thousands separators: `12,480`.
pub fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// The share of up votes, rounded to a whole percent; [`NONE`] if nobody has voted.
pub fn rating(item: &Item) -> String {
    let (up, down) = (u64::from(item.votes_up), u64::from(item.votes_down));
    let total = up + down;
    if total == 0 {
        return NONE.to_owned();
    }
    format!("{}%", (up * 200 + total) / (2 * total))
}

/// The subscriber count with separators, or [`NONE`] if Steam returned none.
pub fn subscribers(item: &Item) -> String {
    item.subscriptions.map_or_else(|| NONE.to_owned(), grouped)
}

/// `description` as plain text: BBCode tags dropped, list items marked with a dash, and whitespace runs collapsed to
/// one space.
pub fn plain(description: &str) -> String {
    let mut text = String::with_capacity(description.len());
    let mut rest = description;
    while let Some(open) = rest.find('[') {
        text.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find(']') {
            Some(close) if is_tag(&after[..close]) => {
                let name = &after[..close];
                text.push_str(if name == "*" { " - " } else { " " });
                rest = &after[close + 1..];
            }
            _ => {
                text.push('[');
                rest = after;
            }
        }
    }
    text.push_str(rest);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether the text between a `[` and the next `]` is a BBCode tag: `*`, or an alphanumeric name, optionally with a
/// leading `/` (closing tag) or a trailing `=value`.
fn is_tag(inside: &str) -> bool {
    if inside == "*" {
        return true;
    }
    let name = inside.strip_prefix('/').unwrap_or(inside);
    let name = name.split_once('=').map_or(name, |(name, _)| name);
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Wraps `text` at word boundaries into at most `lines` lines of at most `width` columns (see `columns`). A word
/// longer than a line is split. If text is left over, the last line is cut back to whole words and ends in "...".
pub fn wrap(text: &str, width: usize, lines: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut cut = false;
    for word in text.split_whitespace().flat_map(|word| pieces(word, width)) {
        let fits = line.is_empty() || columns(&line) + 1 + columns(&word) <= width;
        if fits {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(&word);
            continue;
        }
        if out.len() + 1 >= lines {
            cut = true;
            break;
        }
        out.push(std::mem::replace(&mut line, word));
    }
    if !line.is_empty() && out.len() < lines {
        out.push(line);
    }
    if cut && let Some(last) = out.last_mut() {
        let mut kept = last.as_str();
        while columns(kept) + 3 > width {
            match kept.rsplit_once(' ') {
                Some((head, _)) => kept = head,
                None => break,
            }
        }
        let (kept, _) = split_at(kept, width.saturating_sub(3));
        *last = format!("{kept}...");
    }
    out
}

/// Splits `word` into pieces of at most `width` columns, each at least one character long.
fn pieces(word: &str, width: usize) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut rest = word;
    while let Some(first) = rest.chars().next() {
        let (piece, _) = split_at(rest, width);
        let piece = if piece.is_empty() {
            &rest[..first.len_utf8()]
        } else {
            piece
        };
        pieces.push(piece.to_owned());
        rest = &rest[piece.len()..];
    }
    pieces
}

fn split_at(text: &str, width: usize) -> (&str, &str) {
    let mut taken = 0;
    let end = text.char_indices().find_map(|(at, ch)| {
        taken += column_width(ch);
        (taken > width).then_some(at)
    });
    text.split_at(end.unwrap_or(text.len()))
}

/// The drawn width of `text` in columns. East Asian wide characters take two.
fn columns(text: &str) -> usize {
    text.chars().map(column_width).sum()
}

/// 2 for the blocks Unicode's East Asian Width property marks wide or fullwidth, otherwise 1.
fn column_width(ch: char) -> usize {
    match u32::from(ch) {
        0x1100..=0x115f
        | 0x2e80..=0xa4cf
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xfe30..=0xfe6f
        | 0xff01..=0xff60
        | 0xffe0..=0xffe6
        | 0x1f300..=0x1faff
        | 0x20000..=0x3fffd => 2,
        _ => 1,
    }
}

/// The civil date `days` after 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (
        year,
        u32::try_from(month).expect("1 to 12"),
        u32::try_from(day).expect("1 to 31"),
    )
}

#[cfg(test)]
mod tests;
