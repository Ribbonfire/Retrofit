//! Word wrapping for the setup's labels.
//!
//! Lines break at spaces and after path separators, so a long path breaks between folders instead of running out of
//! its box. A word wider than the line breaks between characters. Line breaks already in the text are kept.

/// Splits `text` into lines no wider than `width`, as measured by `measure`.
pub fn wrap(text: &str, width: i32, measure: &dyn Fn(&str) -> i32) -> Vec<String> {
    let mut lines = Vec::new();
    for hard in text.split('\n') {
        let hard = hard.trim_end_matches('\r');
        let mut line = String::new();
        for piece in pieces(hard) {
            let candidate = format!("{line}{piece}");
            if measure(candidate.trim_end()) <= width {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                lines.push(line.trim_end().to_owned());
                line.clear();
            }
            if measure(piece.trim_end()) <= width {
                line.push_str(piece);
            } else {
                line = broken(piece, width, measure, &mut lines);
            }
        }
        lines.push(line.trim_end().to_owned());
    }
    lines
}

// Cuts the text after each space and path separator; the separator stays with the piece before it.
fn pieces(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut start = 0;
    for (at, character) in text.char_indices() {
        if matches!(character, ' ' | '\\' | '/') {
            let end = at + character.len_utf8();
            pieces.push(&text[start..end]);
            start = end;
        }
    }
    if start < text.len() {
        pieces.push(&text[start..]);
    }
    pieces
}

// Breaks a piece wider than the line between characters, pushing the full lines and returning the remainder.
fn broken(
    piece: &str,
    width: i32,
    measure: &dyn Fn(&str) -> i32,
    lines: &mut Vec<String>,
) -> String {
    let mut line = String::new();
    for character in piece.chars() {
        let candidate = format!("{line}{character}");
        if !line.is_empty() && measure(candidate.trim_end()) > width {
            lines.push(line);
            line = character.to_string();
        } else {
            line = candidate;
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ten pixels a character.
    fn fixed(text: &str) -> i32 {
        i32::try_from(text.chars().count()).expect("short") * 10
    }

    #[test]
    fn words_wrap_at_spaces() {
        assert_eq!(
            wrap("Start Scrap Mechanic as usual", 120, &fixed),
            ["Start Scrap", "Mechanic as", "usual"]
        );
    }

    #[test]
    fn a_path_breaks_after_its_backslashes() {
        assert_eq!(
            wrap(
                r"Write DLLModules\Retrofit\0.4.0\retrofit_core.dll",
                200,
                &fixed
            ),
            [
                r"Write DLLModules\",
                r"Retrofit\0.4.0\",
                "retrofit_core.dll"
            ]
        );
    }

    #[test]
    fn a_word_wider_than_the_line_breaks_between_characters() {
        assert_eq!(
            wrap("abcdefghij kl", 40, &fixed),
            ["abcd", "efgh", "ij", "kl"]
        );
    }

    #[test]
    fn line_breaks_and_empty_lines_are_kept() {
        assert_eq!(wrap("one\r\n\r\ntwo", 100, &fixed), ["one", "", "two"]);
        assert_eq!(wrap("", 100, &fixed), [""]);
    }

    #[test]
    fn every_line_fits_and_nothing_is_lost() {
        let text = r"Could not write D:\SteamLibrary\steamapps\common\Scrap Mechanic\Release\vcruntime140_1.dll: Access is denied. (os error 5)";
        for width in [30, 70, 150, 400] {
            let lines = wrap(text, width, &fixed);
            assert!(
                lines.iter().all(|line| fixed(line) <= width),
                "{width}: {lines:?}"
            );
            let joined: String = lines.concat();
            assert_eq!(joined.replace(' ', ""), text.replace(' ', ""), "{width}");
        }
    }
}
