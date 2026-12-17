//! `retrofit-update.txt`, the signed manifest an update feed publishes for its newest release:
//!
//! ```text
//! product retrofit
//! version 0.4.1
//! loader_abi 1
//! file retrofit_core.dll 734208 <sha256>
//! asset retrofit_core-0.4.1.dll
//! ```
//!
//! Every line is required exactly once. An unknown key rejects the whole file: a later format will get a file name of
//! its own, so a build keeps reading the format it knows and never half-reads a newer one. The file names no paths:
//! the install folder comes from the version, which has a single spelling, and the asset name must match the version.

use std::fmt;
use std::io;

use crate::layout;
use crate::sha256;
use crate::version::Version;

/// The manifest's name on the feed.
pub const FILE: &str = "retrofit-update.txt";
/// Size limit; a longer file is refused before any of it is parsed.
pub const MOST_BYTES: usize = 4096;
const PRODUCT: &str = "retrofit";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: Version,
    /// The loader ABI the core was built for ([`crate::abi::ABI`]).
    pub loader_abi: u32,
    /// The size and SHA-256 of `retrofit_core.dll`.
    pub size: u64,
    pub sha256: String,
    /// The core's file name on the feed, always [`asset_name`] of the version.
    pub asset: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestError(String);

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ManifestError {}

/// The core's file name on the feed for `version`.
pub fn asset_name(version: Version) -> String {
    format!("retrofit_core-{version}.dll")
}

impl Manifest {
    pub fn parse(bytes: &[u8]) -> Result<Self, ManifestError> {
        if bytes.len() > MOST_BYTES {
            return Err(ManifestError(format!(
                "{FILE} is longer than {MOST_BYTES} bytes"
            )));
        }
        let text = std::str::from_utf8(bytes)
            .ok()
            .filter(|text| text.is_ascii())
            .ok_or_else(|| ManifestError(format!("{FILE} is not plain ASCII text")))?;
        let mut product = None;
        let mut version = None;
        let mut loader_abi = None;
        let mut file = None;
        let mut asset = None;
        for (index, line) in text.lines().enumerate() {
            let number = index + 1;
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut words = line.split(' ');
            let key = words.next().unwrap_or_default();
            let values: Vec<&str> = words.collect();
            match key {
                "product" => set(&mut product, one(number, &values)?, number, key)?,
                "version" => {
                    let parsed = one(number, &values)?
                        .parse::<Version>()
                        .map_err(|error| bad(number, error))?;
                    set(&mut version, parsed, number, key)?;
                }
                "loader_abi" => {
                    let abi = digits(one(number, &values)?)
                        .ok_or_else(|| bad(number, "loader_abi is not a number"))?;
                    set(&mut loader_abi, abi, number, key)?;
                }
                "file" => set(&mut file, core_file(number, &values)?, number, key)?,
                "asset" => set(&mut asset, one(number, &values)?, number, key)?,
                _ => return Err(bad(number, format!("unknown key '{key}'"))),
            }
        }
        let product = product.ok_or_else(|| missing("product"))?;
        if product != PRODUCT {
            return Err(ManifestError(format!(
                "{FILE} is for '{product}', not {PRODUCT}"
            )));
        }
        let version = version.ok_or_else(|| missing("version"))?;
        let loader_abi = loader_abi.ok_or_else(|| missing("loader_abi"))?;
        let (size, sha256) = file.ok_or_else(|| missing("file"))?;
        let asset = asset.ok_or_else(|| missing("asset"))?;
        let expected = asset_name(version);
        if asset != expected {
            return Err(ManifestError(format!(
                "{FILE}: the asset '{asset}' is not {expected}"
            )));
        }
        Ok(Self {
            version,
            loader_abi,
            size,
            sha256,
            asset: expected,
        })
    }

    /// The manifest for `core`, the core binary of `version` built for loader ABI `loader_abi`.
    pub fn of_core(version: Version, loader_abi: u32, core: &[u8]) -> io::Result<Self> {
        Ok(Self {
            version,
            loader_abi,
            size: core.len() as u64,
            sha256: sha256::hex_digest(core)?,
            asset: asset_name(version),
        })
    }

    /// The manifest text, which [`Manifest::parse`] reads back unchanged.
    pub fn to_text(&self) -> String {
        format!(
            "product {PRODUCT}\r\nversion {}\r\nloader_abi {}\r\nfile {} {} {}\r\nasset {}\r\n",
            self.version,
            self.loader_abi,
            layout::CORE_FILE,
            self.size,
            self.sha256,
            self.asset
        )
    }
}

// `file retrofit_core.dll <size> <sha256>`: the only file a version holds, no larger than a core can be.
fn core_file(line: usize, values: &[&str]) -> Result<(u64, String), ManifestError> {
    let [name, size, digest] = values else {
        return Err(bad(line, "file is not '<name> <size> <sha256>'"));
    };
    if *name != layout::CORE_FILE {
        return Err(bad(
            line,
            format!("the file '{name}' is not {}", layout::CORE_FILE),
        ));
    }
    let size = digits::<u64>(size)
        .filter(|&size| size > 0 && size <= layout::MOST_CORE_BYTES)
        .ok_or_else(|| {
            bad(
                line,
                format!("the size is not 1 to {} bytes", layout::MOST_CORE_BYTES),
            )
        })?;
    if !sha256::is_hex_digest(digest) {
        return Err(bad(line, "the digest is not a lowercase SHA-256"));
    }
    Ok((size, (*digest).to_owned()))
}

// Plain decimal digits only; Rust's `parse` would also accept a leading '+'.
fn digits<T: std::str::FromStr>(text: &str) -> Option<T> {
    text.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| text.parse().ok())
        .flatten()
}

fn one<'a>(line: usize, values: &[&'a str]) -> Result<&'a str, ManifestError> {
    match values {
        [value] if !value.is_empty() => Ok(value),
        _ => Err(bad(line, "expected one value")),
    }
}

fn set<T>(field: &mut Option<T>, value: T, line: usize, key: &str) -> Result<(), ManifestError> {
    if field.replace(value).is_some() {
        return Err(bad(line, format!("a second '{key}' line")));
    }
    Ok(())
}

fn bad(line: usize, what: impl fmt::Display) -> ManifestError {
    ManifestError(format!("{FILE} line {line}: {what}"))
}

fn missing(key: &str) -> ManifestError {
    ManifestError(format!("{FILE}: no '{key}' line"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIGEST: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    fn text(lines: &[&str]) -> String {
        lines.iter().map(|line| format!("{line}\r\n")).collect()
    }

    fn good() -> Vec<String> {
        vec![
            "product retrofit".to_owned(),
            "version 0.4.1".to_owned(),
            "loader_abi 1".to_owned(),
            format!("file retrofit_core.dll 734208 {DIGEST}"),
            "asset retrofit_core-0.4.1.dll".to_owned(),
        ]
    }

    fn parse(lines: &[String]) -> Result<Manifest, ManifestError> {
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        Manifest::parse(text(&lines).as_bytes())
    }

    fn with(index: usize, line: &str) -> Vec<String> {
        let mut lines = good();
        lines[index] = line.to_owned();
        lines
    }

    #[test]
    fn a_core_s_manifest_is_written_as_parse_reads_it_and_as_published() {
        let core = b"MZ a stand-in core";
        let manifest =
            Manifest::of_core("0.4.1".parse().expect("a version"), 1, core).expect("hashed");
        assert_eq!(manifest.size, core.len() as u64);
        assert_eq!(manifest.sha256, sha256::hex_digest(core).expect("hashed"));
        assert_eq!(manifest.asset, "retrofit_core-0.4.1.dll");
        assert_eq!(Manifest::parse(manifest.to_text().as_bytes()), Ok(manifest));
        let good = good();
        let lines: Vec<&str> = good.iter().map(String::as_str).collect();
        let published = parse(&good).expect("a good manifest");
        assert_eq!(published.to_text(), text(&lines));
    }

    #[test]
    fn a_release_reads_back_as_published() {
        let manifest = parse(&good()).expect("a good manifest");
        assert_eq!(
            manifest,
            Manifest {
                version: "0.4.1".parse().expect("a version"),
                loader_abi: 1,
                size: 734_208,
                sha256: DIGEST.to_owned(),
                asset: "retrofit_core-0.4.1.dll".to_owned(),
            }
        );
    }

    #[test]
    fn lines_in_any_order_with_comments_and_lf_endings_read_the_same() {
        let mut lines = good();
        lines.reverse();
        lines.insert(0, "# Retrofit 0.4.1".to_owned());
        let text = lines.join("\n");
        assert_eq!(Manifest::parse(text.as_bytes()), parse(&good()));
    }

    #[test]
    fn every_line_is_required() {
        for (index, key) in ["product", "version", "loader_abi", "file", "asset"]
            .iter()
            .enumerate()
        {
            let mut lines = good();
            lines.remove(index);
            let error = parse(&lines).expect_err("a line missing");
            assert_eq!(error.to_string(), format!("{FILE}: no '{key}' line"));
        }
    }

    #[test]
    fn a_second_line_of_a_key_is_refused() {
        let mut lines = good();
        lines.push("version 0.4.2".to_owned());
        assert_eq!(
            parse(&lines).expect_err("two versions").to_string(),
            format!("{FILE} line 6: a second 'version' line")
        );
    }

    #[test]
    fn an_unknown_key_refuses_the_file() {
        let mut lines = good();
        lines.push("expires 2027-01-01".to_owned());
        assert!(
            parse(&lines)
                .expect_err("unknown key")
                .to_string()
                .ends_with("unknown key 'expires'")
        );
    }

    #[test]
    fn another_product_is_refused() {
        let error = parse(&with(0, "product fastphysics")).expect_err("another product");
        assert_eq!(
            error.to_string(),
            format!("{FILE} is for 'fastphysics', not retrofit")
        );
    }

    #[test]
    fn a_version_must_have_its_one_spelling() {
        for version in ["0.4", "0.04.1", "v0.4.1", "0.4.1-beta", "..", "0.4.1 0.4.2"] {
            let lines = with(1, &format!("version {version}"));
            assert!(parse(&lines).is_err(), "{version}");
        }
    }

    #[test]
    fn the_asset_must_be_the_versions_own_name() {
        for asset in [
            "retrofit_core-0.4.2.dll",
            "..\\retrofit.dll",
            "retrofit_core-0.4.1.dll.exe",
            "RETROFIT_CORE-0.4.1.DLL",
        ] {
            let error = parse(&with(4, &format!("asset {asset}"))).expect_err(asset);
            assert!(
                error.to_string().contains("is not retrofit_core-0.4.1.dll"),
                "{error}"
            );
        }
    }

    #[test]
    fn the_file_must_be_the_core_with_a_bounded_size_and_a_digest() {
        let refused = [
            format!("file retrofit.dll 734208 {DIGEST}"),
            format!("file ..\\retrofit_core.dll 734208 {DIGEST}"),
            format!("file retrofit_core.dll 0 {DIGEST}"),
            format!("file retrofit_core.dll 16777217 {DIGEST}"),
            format!("file retrofit_core.dll +734208 {DIGEST}"),
            format!("file retrofit_core.dll 734208 {}", DIGEST.to_uppercase()),
            format!("file retrofit_core.dll 734208 {}", &DIGEST[1..]),
            "file retrofit_core.dll 734208".to_owned(),
        ];
        for line in &refused {
            assert!(parse(&with(3, line)).is_err(), "{line}");
        }
        let largest = with(3, &format!("file retrofit_core.dll 16777216 {DIGEST}"));
        assert_eq!(parse(&largest).expect("16 MiB").size, 16 << 20);
    }

    #[test]
    fn the_abi_is_a_plain_number() {
        for abi in ["+1", "-1", "one", "4294967296", ""] {
            assert!(
                parse(&with(2, &format!("loader_abi {abi}"))).is_err(),
                "{abi}"
            );
        }
        assert_eq!(
            parse(&with(2, "loader_abi 2")).expect("abi 2").loader_abi,
            2
        );
    }

    #[test]
    fn a_long_or_binary_file_is_refused_before_it_is_read() {
        let mut long = text(&["product retrofit"]).into_bytes();
        long.resize(MOST_BYTES + 1, b'#');
        assert_eq!(
            Manifest::parse(&long).expect_err("too long").to_string(),
            format!("{FILE} is longer than {MOST_BYTES} bytes")
        );
        let lines = good().join("\n") + "\n# caf\u{e9}";
        assert!(Manifest::parse(lines.as_bytes()).is_err());
        assert!(Manifest::parse(&[0xff, 0xfe, b'p']).is_err());
    }
}
