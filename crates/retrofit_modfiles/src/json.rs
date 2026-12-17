//! A strict JSON parser for small untrusted files.
//!
//! Input must be UTF-8 with bounded nesting, finite numbers, no duplicate keys and nothing after the value. `//` and
//! `/* */` comments are skipped, as the game's own JSON reader skips them. [`Value::write`] produces plain compact JSON
//! that any reader parses the same way, however odd the original text was.

use std::fmt;

/// Maximum nesting of lists and objects.
const JSON_DEPTH: usize = 8;
/// Maximum keys in one object.
const JSON_MEMBERS: usize = 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<Value>),
    /// Members in file order.
    Object(Vec<(String, Value)>),
}

impl Value {
    /// The value's type as named in messages to the mod's author.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "true or false",
            Self::Number(_) => "a number",
            Self::Text(_) => "a text",
            Self::List(_) => "a list",
            Self::Object(_) => "an object",
        }
    }

    /// Serializes as compact JSON: no comments, no whitespace, and only the escapes JSON requires.
    pub fn write(&self) -> String {
        let mut text = String::new();
        self.write_to(&mut text);
        text
    }

    fn write_to(&self, text: &mut String) {
        match self {
            Self::Null => text.push_str("null"),
            Self::Bool(value) => text.push_str(&value.to_string()),
            Self::Number(value) => text.push_str(&number_text(*value)),
            Self::Text(value) => write_text(text, value),
            Self::List(items) => {
                text.push('[');
                for (at, item) in items.iter().enumerate() {
                    if at > 0 {
                        text.push(',');
                    }
                    item.write_to(text);
                }
                text.push(']');
            }
            Self::Object(fields) => {
                text.push('{');
                for (at, (name, value)) in fields.iter().enumerate() {
                    if at > 0 {
                        text.push(',');
                    }
                    write_text(text, name);
                    text.push(':');
                    value.write_to(text);
                }
                text.push('}');
            }
        }
    }
}

// Large and tiny magnitudes use an exponent. Written out, 1e308 is 309 digits, and a hostile file may hold a hundred
// thousand such numbers.
fn number_text(value: f64) -> String {
    let size = value.abs();
    if size == 0.0 || (1e-5..1e17).contains(&size) {
        value.to_string()
    } else {
        format!("{value:e}")
    }
}

fn write_text(text: &mut String, value: &str) {
    text.push('"');
    for letter in value.chars() {
        match letter {
            '"' | '\\' => text.extend(['\\', letter]),
            '\0'..='\x1f' => text.push_str(&format!("\\u{:04x}", u32::from(letter))),
            _ => text.push(letter),
        }
    }
    text.push('"');
}

/// Why and where parsing failed. Line and column are 1-based, counted in characters as an editor shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub line: usize,
    pub column: usize,
    pub why: &'static str,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}, column {}: {}",
            self.line, self.column, self.why
        )
    }
}

pub fn parse(bytes: &[u8]) -> Result<Value, Refused> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let text = std::str::from_utf8(bytes)
        .map_err(|error| refused_at(bytes, error.valid_up_to(), "not UTF-8 text"))?;
    let mut reader = Reader { text, at: 0 };
    let value = reader
        .document()
        .map_err(|why| refused_at(bytes, reader.at, why))?;
    Ok(value)
}

fn refused_at(bytes: &[u8], at: usize, why: &'static str) -> Refused {
    let before = &bytes[..at.min(bytes.len())];
    let line_start = before
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |newline| newline + 1);
    Refused {
        line: 1 + before.iter().filter(|&&byte| byte == b'\n').count(),
        column: 1 + String::from_utf8_lossy(&before[line_start..])
            .chars()
            .count(),
        why,
    }
}

struct Reader<'a> {
    text: &'a str,
    /// Byte offset, always on a char boundary.
    at: usize,
}

impl Reader<'_> {
    fn document(&mut self) -> Result<Value, &'static str> {
        self.skip_blank()?;
        let value = self.value(0)?;
        self.skip_blank()?;
        if self.at < self.text.len() {
            return Err("something follows the end of the file's value");
        }
        Ok(value)
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn take(&mut self, expected: u8) -> bool {
        let taken = self.peek() == Some(expected);
        self.at += usize::from(taken);
        taken
    }

    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn skip_blank(&mut self) -> Result<(), &'static str> {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\r' | b'\n') => self.at += 1,
                Some(b'/') if self.rest().starts_with("//") => {
                    // The game's reader also ends a line comment at a lone carriage return.
                    let end = self.rest().find(['\n', '\r']);
                    self.at += end.unwrap_or(self.rest().len());
                }
                Some(b'/') if self.rest().starts_with("/*") => {
                    let end = self.rest()[2..].find("*/").ok_or("a comment has no end")?;
                    self.at += 2 + end + 2;
                }
                _ => return Ok(()),
            }
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, &'static str> {
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.list(depth),
            Some(b'"') => self.string().map(Value::Text),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => [
                ("true", Value::Bool(true)),
                ("false", Value::Bool(false)),
                ("null", Value::Null),
            ]
            .into_iter()
            .find(|(word, _)| self.rest().starts_with(word))
            .map(|(word, value)| {
                self.at += word.len();
                value
            })
            .ok_or("a value was expected here"),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value, &'static str> {
        let mut entries: Vec<(String, Value)> = Vec::new();
        self.members(depth, b'}', |reader| {
            if reader.peek() != Some(b'"') {
                return Err("a name in quotes was expected here");
            }
            let name = reader.string()?;
            if entries.len() == JSON_MEMBERS {
                return Err("an object has too many names");
            }
            if entries.iter().any(|(known, _)| *known == name) {
                return Err("this name is in the object twice");
            }
            reader.skip_blank()?;
            if !reader.take(b':') {
                return Err("a colon was expected here");
            }
            reader.skip_blank()?;
            let value = reader.value(depth + 1)?;
            entries.push((name, value));
            Ok(())
        })?;
        Ok(Value::Object(entries))
    }

    fn list(&mut self, depth: usize) -> Result<Value, &'static str> {
        let mut items = Vec::new();
        self.members(depth, b']', |reader| {
            items.push(reader.value(depth + 1)?);
            Ok(())
        })?;
        Ok(Value::List(items))
    }

    // Reads the comma-separated members from the opening bracket at `self.at` up to `close`.
    fn members(
        &mut self,
        depth: usize,
        close: u8,
        mut member: impl FnMut(&mut Self) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        if depth >= JSON_DEPTH {
            return Err("nested too deep");
        }
        self.at += 1;
        self.skip_blank()?;
        if self.take(close) {
            return Ok(());
        }
        loop {
            member(self)?;
            self.skip_blank()?;
            if self.take(close) {
                return Ok(());
            }
            if !self.take(b',') {
                return Err("a comma or the closing bracket was expected here");
            }
            self.skip_blank()?;
        }
    }

    fn string(&mut self) -> Result<String, &'static str> {
        self.at += 1;
        let mut text = String::new();
        loop {
            let Some(next) = self.rest().chars().next() else {
                return Err("a text has no closing quote");
            };
            match next {
                '"' => {
                    self.at += 1;
                    return Ok(text);
                }
                '\\' => {
                    self.at += 1;
                    text.push(self.escape()?);
                }
                '\0'..='\x1f' => return Err("a text runs over the line's end"),
                _ => {
                    self.at += next.len_utf8();
                    text.push(next);
                }
            }
        }
    }

    fn escape(&mut self) -> Result<char, &'static str> {
        const UNKNOWN: &str = "an unknown escape; a folder's slash is /";
        let escaped = self.peek().ok_or("a text has no closing quote")?;
        let plain = match escaped {
            b'"' | b'\\' | b'/' => char::from(escaped),
            b'b' => '\x08',
            b'f' => '\x0c',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                self.at += 1;
                return self.unicode();
            }
            _ => return Err(UNKNOWN),
        };
        self.at += 1;
        Ok(plain)
    }

    // After `\u`: one code unit, or a surrogate pair.
    fn unicode(&mut self) -> Result<char, &'static str> {
        const BROKEN: &str = "a broken \\u escape";
        let first = self.code_unit().ok_or(BROKEN)?;
        let second = if (0xd800..0xdc00).contains(&first) {
            if !self.rest().starts_with("\\u") {
                return Err(BROKEN);
            }
            self.at += 2;
            Some(self.code_unit().ok_or(BROKEN)?)
        } else {
            None
        };
        char::decode_utf16([first].into_iter().chain(second))
            .next()
            .and_then(Result::ok)
            .ok_or(BROKEN)
    }

    fn code_unit(&mut self) -> Option<u16> {
        let digits = self.text.get(self.at..self.at + 4)?;
        if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        self.at += 4;
        u16::from_str_radix(digits, 16).ok()
    }

    fn number(&mut self) -> Result<Value, &'static str> {
        const BROKEN: &str = "a broken number";
        let start = self.at;
        self.take(b'-');
        if !self.take(b'0') && self.digits() == 0 {
            return Err(BROKEN);
        }
        if self.take(b'.') && self.digits() == 0 {
            return Err(BROKEN);
        }
        if self.take(b'e') || self.take(b'E') {
            if !self.take(b'+') {
                self.take(b'-');
            }
            if self.digits() == 0 {
                return Err(BROKEN);
            }
        }
        self.text[start..self.at]
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .map(Value::Number)
            .ok_or("a number is too large")
    }

    fn digits(&mut self) -> usize {
        let start = self.at;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        self.at - start
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn why(text: &str) -> &'static str {
        parse(text.as_bytes()).expect_err(text).why
    }

    fn text(value: &str) -> Value {
        Value::Text(value.to_owned())
    }

    #[test]
    fn every_kind_of_value_is_read() {
        let read = parse(
            br#"{"a": [1, -0.5, 2.5e+2, 1E-1, 0], "b": true, "c": false, "d": null, "e": {}, "f": [], "g": "x"}"#,
        );
        let numbers = [1.0, -0.5, 250.0, 0.1, 0.0].map(Value::Number).to_vec();
        let entries = [
            ("a", Value::List(numbers)),
            ("b", Value::Bool(true)),
            ("c", Value::Bool(false)),
            ("d", Value::Null),
            ("e", Value::Object(Vec::new())),
            ("f", Value::List(Vec::new())),
            ("g", text("x")),
        ];
        let entries = entries.map(|(name, value)| (name.to_owned(), value));
        assert_eq!(read, Ok(Value::Object(entries.to_vec())));
    }

    #[test]
    fn a_byte_order_mark_blanks_and_comments_are_passed_over() {
        let read = parse(b"\xef\xbb\xbf // the first\r\n\t/* a * b */ [ /**/ 1 // last\n ] // end");
        assert_eq!(read, Ok(Value::List(vec![Value::Number(1.0)])));
    }

    #[test]
    fn a_carriage_return_ends_a_comment_as_it_does_in_the_game() {
        assert_eq!(parse(b"[1 //\r , 2 //\n ]"), parse(b"[1, 2]"));
    }

    #[test]
    fn a_value_written_back_reads_the_same() {
        let value = parse(
            br#"{ /* a */ "a\"\\\u0001\n": [1, -0.5, 2.5e+2, 1e-9, 3e20], "\u00e9/": {"t": true, "n": null}, "e": [{}, []] }"#,
        )
        .expect("read");
        let written = value.write();
        assert_eq!(
            written,
            "{\"a\\\"\\\\\\u0001\\u000a\":[1,-0.5,250,1e-9,3e20],\
             \"\u{e9}/\":{\"t\":true,\"n\":null},\"e\":[{},[]]}"
        );
        assert_eq!(parse(written.as_bytes()), Ok(value));
    }

    #[test]
    fn a_number_written_back_is_the_same_double_in_few_letters() {
        for number in [
            0.0,
            -0.0,
            5e-324,
            f64::MAX,
            -f64::MIN_POSITIVE,
            9.999_999_999_999_999e-6,
            1.234_567_890_123_456_7e-5,
            99_999_999_999_999_984.0,
            1e17,
        ] {
            let written = Value::Number(number).write();
            assert!(written.len() <= 24, "{written}");
            let Ok(Value::Number(read)) = parse(written.as_bytes()) else {
                panic!("{written} is no number");
            };
            assert_eq!(read.to_bits(), number.to_bits(), "{written}");
        }
    }

    #[test]
    fn escapes_are_read() {
        let read = parse(br#""\"\\\/\b\f\n\r\t\u0041\u00e9\ud83d\ude00""#);
        assert_eq!(read, Ok(text("\"\\/\u{8}\u{c}\n\r\tA\u{e9}\u{1f600}")));
    }

    #[test]
    fn broken_texts_are_refused() {
        for (broken, expected) in [
            (r#""a"#, "a text has no closing quote"),
            (r#""\"#, "a text has no closing quote"),
            ("\"a\nb\"", "a text runs over the line's end"),
            (r#""C:\skins""#, "an unknown escape; a folder's slash is /"),
            (r#""\u12""#, "a broken \\u escape"),
            (r#""\u+123""#, "a broken \\u escape"),
            (r#""\ud83d""#, "a broken \\u escape"),
            (r#""\ud83d\u0041""#, "a broken \\u escape"),
            (r#""\ude00""#, "a broken \\u escape"),
            ("\"\\u00\u{e9}0\"", "a broken \\u escape"),
        ] {
            assert_eq!(why(broken), expected, "{broken}");
        }
    }

    #[test]
    fn broken_numbers_are_refused() {
        for broken in ["-", "1.", ".5", "1e", "1e+", "-a"] {
            assert!(parse(broken.as_bytes()).is_err(), "{broken}");
        }
        for broken in ["01", "+1", "NaN", "Infinity", "0x10"] {
            assert!(parse(broken.as_bytes()).is_err(), "{broken}");
        }
        assert_eq!(why("1e999"), "a number is too large");
        assert_eq!(why("-1e999"), "a number is too large");
    }

    #[test]
    fn broken_structure_is_refused() {
        for (broken, expected) in [
            ("", "a value was expected here"),
            ("[1,]", "a value was expected here"),
            ("[1 2]", "a comma or the closing bracket was expected here"),
            ("[1", "a comma or the closing bracket was expected here"),
            ("{\"a\":1,}", "a name in quotes was expected here"),
            ("{a:1}", "a name in quotes was expected here"),
            ("{\"a\" 1}", "a colon was expected here"),
            ("{\"a\":1,\"a\":2}", "this name is in the object twice"),
            ("1 2", "something follows the end of the file's value"),
            ("/* open", "a comment has no end"),
            ("tru", "a value was expected here"),
        ] {
            assert_eq!(why(broken), expected, "{broken}");
        }
    }

    #[test]
    fn nesting_stops_at_the_limit() {
        let nested = |depth: usize| "[".repeat(depth) + &"]".repeat(depth);
        assert!(parse(nested(JSON_DEPTH).as_bytes()).is_ok());
        assert_eq!(why(&nested(JSON_DEPTH + 1)), "nested too deep");
        assert_eq!(why(&"[".repeat(200_000)), "nested too deep");
        assert_eq!(why(&"{\"a\":".repeat(200_000)), "nested too deep");
    }

    #[test]
    fn an_object_has_a_bounded_number_of_names() {
        let object = |count: usize| {
            let names: Vec<String> = (0..count).map(|at| format!("\"{at}\":0")).collect();
            format!("{{{}}}", names.join(","))
        };
        assert!(parse(object(JSON_MEMBERS).as_bytes()).is_ok());
        assert_eq!(
            why(&object(JSON_MEMBERS + 1)),
            "an object has too many names"
        );
    }

    #[test]
    fn a_refusal_says_where() {
        let refused = parse("{\n  \"\u{e9}\": ?\n}".as_bytes()).expect_err("not a value");
        assert_eq!((refused.line, refused.column), (2, 8));
        let refused = parse(b"[1,\n\xff]").expect_err("not UTF-8");
        assert_eq!(refused.to_string(), "line 2, column 1: not UTF-8 text");
    }
}
