//! Plain stand-ins for characters a font cannot draw. Steam names and Workshop titles are full of letters styled as
//! symbols (small capitals, mathematical, full-width and circled letters) and of typographic marks that have a plain
//! ASCII equivalent; each maps to the letters or mark it represents.

/// What to write instead of a character the font cannot draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    /// A small capital, written as the capital. Either all small capitals in a text are folded or none are, so a name
    /// never ends up mixing the two.
    SmallCapital(char),
    Char(char),
    Text(&'static str),
    /// Has no visible form: joiners, direction marks, variation selectors, and combining accents.
    Invisible,
    /// No stand-in exists.
    Nothing,
}

const SMALL_CAPITALS: [(char, char); 25] = [
    ('ᴀ', 'A'),
    ('ʙ', 'B'),
    ('ᴄ', 'C'),
    ('ᴅ', 'D'),
    ('ᴇ', 'E'),
    ('ꜰ', 'F'),
    ('ɢ', 'G'),
    ('ʜ', 'H'),
    ('ɪ', 'I'),
    ('ᴊ', 'J'),
    ('ᴋ', 'K'),
    ('ʟ', 'L'),
    ('ᴍ', 'M'),
    ('ɴ', 'N'),
    ('ᴏ', 'O'),
    ('ᴘ', 'P'),
    ('ꞯ', 'Q'),
    ('ʀ', 'R'),
    ('ꜱ', 'S'),
    ('ᴛ', 'T'),
    ('ᴜ', 'U'),
    ('ᴠ', 'V'),
    ('ᴡ', 'W'),
    ('ʏ', 'Y'),
    ('ᴢ', 'Z'),
];

/// The mathematical letters Unicode places in Letterlike Symbols instead of their own block, plus the other letter
/// forms in that block.
const LETTERLIKE: [(char, char); 26] = [
    ('ℂ', 'C'),
    ('ℊ', 'g'),
    ('ℋ', 'H'),
    ('ℌ', 'H'),
    ('ℍ', 'H'),
    ('ℎ', 'h'),
    ('ℐ', 'I'),
    ('ℑ', 'I'),
    ('ℒ', 'L'),
    ('ℓ', 'l'),
    ('ℕ', 'N'),
    ('ℙ', 'P'),
    ('ℚ', 'Q'),
    ('ℛ', 'R'),
    ('ℜ', 'R'),
    ('ℝ', 'R'),
    ('ℤ', 'Z'),
    ('ℨ', 'Z'),
    ('ℬ', 'B'),
    ('ℭ', 'C'),
    ('ℯ', 'e'),
    ('ℰ', 'E'),
    ('ℱ', 'F'),
    ('ℳ', 'M'),
    ('ℴ', 'o'),
    ('ℹ', 'i'),
];

/// Ukrainian and Belarusian letters missing from Russian, mapped to the closest letter the game's Chinese, Japanese and
/// Korean fonts draw: a Russian one, or the Latin i for і and ї. Of Cyrillic, those fonts have only Russian.
const CYRILLIC: [(char, char); 10] = [
    ('і', 'i'),
    ('І', 'I'),
    ('ї', 'i'),
    ('Ї', 'I'),
    ('є', 'е'),
    ('Є', 'Е'),
    ('ґ', 'г'),
    ('Ґ', 'Г'),
    ('ў', 'у'),
    ('Ў', 'У'),
];

pub fn fold(ch: char) -> Fold {
    if let Some(&(_, capital)) = SMALL_CAPITALS.iter().find(|(small, _)| *small == ch) {
        return Fold::SmallCapital(capital);
    }
    if let Some(&(_, letter)) = LETTERLIKE
        .iter()
        .chain(&CYRILLIC)
        .find(|(from, _)| *from == ch)
    {
        return Fold::Char(letter);
    }
    match ch {
        // Joiners, direction marks, the soft hyphen, variation selectors, language tags and combining accents.
        '\u{ad}'
        | '\u{61c}'
        | '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}'
        | '\u{feff}'
        | '\u{fe00}'..='\u{fe0f}'
        | '\u{300}'..='\u{36f}'
        | '\u{1ab0}'..='\u{1aff}'
        | '\u{20d0}'..='\u{20ff}'
        | '\u{e0000}'..='\u{e01ef}' => Fold::Invisible,
        '\u{a0}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{202f}' | '\u{205f}' | '\u{3000}' => {
            Fold::Char(' ')
        }
        '‐'..='―' | '−' | '﹣' => Fold::Char('-'),
        '‘'..='‛' | '′' | '‵' => Fold::Char('\''),
        '“'..='‟' | '″' | '‶' => Fold::Char('"'),
        '…' => Fold::Text("..."),
        '•' | '‣' | '●' | '◦' => Fold::Char('*'),
        '™' => Fold::Text("TM"),
        'ﬀ' => Fold::Text("ff"),
        'ﬁ' => Fold::Text("fi"),
        'ﬂ' => Fold::Text("fl"),
        'ﬃ' => Fold::Text("ffi"),
        'ﬄ' => Fold::Text("ffl"),
        // Full-width ASCII sits 0xfee0 above the plain characters.
        '！'..='～' => shifted(ch, 0xfee0),
        '⁰' | '⁴'..='⁹' => shifted(ch, 0x2040),
        '₀'..='₉' => shifted(ch, 0x2050),
        '①'..='⑨' => shifted(ch, 0x242f),
        '⓪' => Fold::Char('0'),
        // Circled and squared capitals, 26 each.
        'Ⓐ'..='Ⓩ' | '🄰'..='🅉' | '🅐'..='🅩' | '🅰'..='🆉' => letter(ch, 'A'),
        'ⓐ'..='ⓩ' => letter(ch, 'a'),
        // Mathematical Alphanumeric Symbols: thirteen styles of the 52 letters, then five styles of the ten digits.
        '\u{1d400}'..='\u{1d6a3}' => {
            let index = (u32::from(ch) - 0x1d400) % 52;
            let first = if index < 26 { 'A' } else { 'a' };
            from_code(u32::from(first) + index % 26)
        }
        '\u{1d7ce}'..='\u{1d7ff}' => from_code(u32::from('0') + (u32::from(ch) - 0x1d7ce) % 10),
        _ => Fold::Nothing,
    }
}

/// The character `distance` code points below `ch`.
fn shifted(ch: char, distance: u32) -> Fold {
    from_code(u32::from(ch).wrapping_sub(distance))
}

/// The letter `ch` represents within its run of 26 styled letters, counted from `first`.
fn letter(ch: char, first: char) -> Fold {
    let run = match ch {
        'Ⓐ'..='Ⓩ' => 'Ⓐ',
        'ⓐ'..='ⓩ' => 'ⓐ',
        '🄰'..='🅉' => '🄰',
        '🅐'..='🅩' => '🅐',
        _ => '🅰',
    };
    from_code(u32::from(first) + (u32::from(ch) - u32::from(run)))
}

fn from_code(code: u32) -> Fold {
    char::from_u32(code).map_or(Fold::Nothing, Fold::Char)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_dressed_up_as_symbols_stand_for_their_letters() {
        for (dressed, plain) in [
            ("ɢʀᴜᴍᴘ ᴋɴɪᴛ ꜰꜱʏꞯ", "GRUMP KNIT FSYQ"),
            ("𝐀𝐳𝑎𝕏𝟘𝟗𝟿", "AzaX099"),
            ("ℂ𝒽ℎℴℤ", "ChhoZ"),
            ("Ａｚ！～０９", "Az!~09"),
            ("ⒶⓏⓐⓩ🄰🅉🅐🅩🅰🆉", "AZazAZAZAZ"),
            ("①⑨⓪⁰⁴⁹₀₉", "19004909"),
            ("їжак Ґєў", "iжак Геу"),
        ] {
            let written: String = dressed
                .chars()
                .map(|ch| match fold(ch) {
                    Fold::SmallCapital(to) | Fold::Char(to) => to,
                    _ => ch,
                })
                .collect();
            assert_eq!(written, plain, "{dressed}");
        }
    }

    #[test]
    fn typographic_marks_stand_for_their_plain_twins_and_joiners_for_nothing() {
        assert_eq!(fold('…'), Fold::Text("..."));
        assert_eq!(fold('–'), Fold::Char('-'));
        assert_eq!(fold('’'), Fold::Char('\''));
        assert_eq!(fold('”'), Fold::Char('"'));
        assert_eq!(fold('\u{3000}'), Fold::Char(' '));
        assert_eq!(fold('ﬃ'), Fold::Text("ffi"));
        for ch in ['\u{200d}', '\u{fe0f}', '\u{301}', '\u{feff}', '\u{e0100}'] {
            assert_eq!(fold(ch), Fold::Invisible, "{ch:?}");
        }
    }

    #[test]
    fn letters_and_pictures_of_their_own_have_no_stand_in() {
        for ch in ['A', 'ж', '喵', '✞', '♛', '😀', '\n', '\u{1d6a4}', '🇺'] {
            assert_eq!(fold(ch), Fold::Nothing, "{ch:?}");
        }
    }
}
