//! Release versions: `major.minor.patch` in plain decimal.
//!
//! A version also names its install folder, so it has exactly one spelling: no sign, no leading zeros and nothing after
//! the patch number.

use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadVersion;

impl fmt::Display for BadVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a version of the form 1.2.3")
    }
}

impl std::error::Error for BadVersion {}

impl FromStr for Version {
    type Err = BadVersion;

    fn from_str(text: &str) -> Result<Self, BadVersion> {
        let mut parts = text.split('.');
        let version = Self {
            major: number(parts.next())?,
            minor: number(parts.next())?,
            patch: number(parts.next())?,
        };
        match parts.next() {
            None => Ok(version),
            Some(_) => Err(BadVersion),
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

// Nine digits at most, so every accepted number fits a u32.
fn number(part: Option<&str>) -> Result<u32, BadVersion> {
    let part = part.ok_or(BadVersion)?;
    let digits = !part.is_empty() && part.len() <= 9 && part.bytes().all(|b| b.is_ascii_digit());
    if !digits || (part.len() > 1 && part.starts_with('0')) {
        return Err(BadVersion);
    }
    part.parse().map_err(|_| BadVersion)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        text.parse().expect("a version")
    }

    #[test]
    fn versions_compare_by_number_not_by_text() {
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert!(v("0.4.1") > v("0.4.0"));
        assert_eq!(v("0.4.0"), v("0.4.0"));
    }

    #[test]
    fn a_version_reads_back_as_written() {
        for text in ["0.0.0", "0.4.0", "12.345.6789", "999999999.0.1"] {
            assert_eq!(v(text).to_string(), text);
        }
    }

    #[test]
    fn anything_but_three_plain_numbers_is_refused() {
        for text in [
            "",
            "0.4",
            "0.4.0.1",
            "0.4.",
            ".4.0",
            "0.04.0",
            "00.4.0",
            "+1.0.0",
            "-1.0.0",
            "1.0.0-rc1",
            " 1.0.0",
            "1.0.0 ",
            "1..0",
            "1000000000.0.0",
            "0x1.0.0",
            "1.0.0\\..",
            "..\\1.0.0",
        ] {
            assert_eq!(text.parse::<Version>(), Err(BadVersion), "{text:?}");
        }
    }

    #[test]
    fn the_workspace_version_is_a_version() {
        assert!(env!("CARGO_PKG_VERSION").parse::<Version>().is_ok());
    }
}
