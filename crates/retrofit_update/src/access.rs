//! The list of Steam accounts allowed to run a Workshop item's test builds.
//!
//! The list sits in the item's own folder, signed under the maintainer's DEV key. Every start reads it from the item as
//! Steam keeps it, so a core held back at an older version still reads the current list: a tester taken off it is
//! locked out from the next start, and one added back is let in again. The core remembers the `issued` time of the
//! newest list it has accepted and refuses an older one, so a list copied back from before a removal does not pass
//! while that record exists.
//!
//! ```text
//! # Who may run Retrofit's test builds. Written by xtask and signed with the DEV key: do not edit.
//! product retrofit
//! item 3843980985
//! issued 1764518400
//! member 76561198000000001
//! member 76561198000000042
//! ```
//!
//! SteamIDs are stored in the clear: any hash of one could be reversed by trying the few billion accounts there are.

use std::path::Path;

use crate::disk;
use crate::tester::{is_individual, number};
use crate::verify::{self, Purpose};

/// The list file in the item's folder.
pub const FILE: &str = "retrofit-access.txt";
/// The list's signature, 128 hex digits.
pub const SIGNATURE_FILE: &str = "retrofit-access.txt.ed25519";
/// Read limit for the list; room for about 600 members.
pub const MOST_BYTES: usize = 16 * 1024;
const HEADER: &str = "# Who may run Retrofit's test builds. Written by xtask and signed with the DEV key: do not edit.";
const PRODUCT: &str = "product retrofit";

/// A signed list of who may run the item's test builds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Access {
    pub item: u64,
    /// Signing time in Unix seconds. A later list replaces an earlier one.
    pub issued: u64,
    /// The SteamID64s it admits, in the order written.
    pub members: Vec<u64>,
}

impl Access {
    /// A list for `item` signed at `issued`.
    pub fn new(item: u64, issued: u64, members: Vec<u64>) -> Result<Self, String> {
        let access = Self {
            item,
            issued,
            members,
        };
        access.valid()?;
        Ok(access)
    }

    pub fn admits(&self, steam_id: u64) -> bool {
        self.members.contains(&steam_id)
    }

    /// The text the DEV key signs.
    pub fn to_text(&self) -> String {
        let mut text = format!(
            "{HEADER}\r\n{PRODUCT}\r\nitem {}\r\nissued {}\r\n",
            self.item, self.issued
        );
        for member in &self.members {
            text += &format!("member {member}\r\n");
        }
        text
    }

    /// Parses `text`, accepting only exactly what `to_text` writes.
    pub fn parse(text: &str) -> Result<Self, String> {
        let body = text
            .strip_prefix(HEADER)
            .and_then(|rest| rest.strip_prefix("\r\n"))
            .and_then(|rest| rest.strip_suffix("\r\n"))
            .ok_or_else(|| {
                format!("{FILE} does not begin with its header and end with a line end")
            })?;
        let mut lines = body.split("\r\n");
        if lines.next() != Some(PRODUCT) {
            return Err(format!("{FILE}'s second line is not '{PRODUCT}'"));
        }
        let mut field = |key: &str| {
            lines
                .next()
                .and_then(|line| line.strip_prefix(key)?.strip_prefix(' '))
                .and_then(number)
                .ok_or_else(|| format!("{FILE} has no '{key}' line where it belongs"))
        };
        let (item, issued) = (field("item")?, field("issued")?);
        let members = lines
            .map(|line| {
                line.strip_prefix("member ")
                    .and_then(number)
                    .ok_or_else(|| format!("{FILE}: '{line}' is no member line"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Self::new(item, issued, members)
    }

    // Every list names a real item and at least one member, each an individual account listed once, and fits the size
    // a core reads.
    fn valid(&self) -> Result<(), String> {
        if self.item == 0 {
            return Err("item 0 is no Workshop item".to_owned());
        }
        if self.members.is_empty() {
            return Err(format!("{FILE} admits no one"));
        }
        for (index, member) in self.members.iter().enumerate() {
            if !is_individual(*member) {
                return Err(format!("{member} is no SteamID64 of a person's account"));
            }
            if self.members[..index].contains(member) {
                return Err(format!("{member} stands in {FILE} twice"));
            }
        }
        let bytes = self.to_text().len();
        if bytes > MOST_BYTES {
            return Err(format!(
                "{FILE} would be {bytes} bytes, over the {MOST_BYTES} a core reads"
            ));
        }
        Ok(())
    }
}

/// Reads the list in the item's `folder`, verifies its signature against this build's key and checks that it is for
/// `item`.
pub fn read(folder: &Path, item: u64) -> Result<Access, String> {
    let read = |name: &str, most: usize| match disk::read_at_most(&folder.join(name), most as u64) {
        Ok(bytes) if bytes.len() > most => Err(format!("{name}: longer than {most} bytes")),
        Ok(bytes) => Ok(bytes),
        Err(error) => Err(format!("{name}: {error}")),
    };
    let text = read(FILE, MOST_BYTES)?;
    let signature = read(SIGNATURE_FILE, verify::MOST_BYTES)?;
    verify::signed(Purpose::Access, SIGNATURE_FILE, &text, &signature)
        .map_err(|error| error.to_string())?;
    let text = std::str::from_utf8(&text).map_err(|_| format!("{FILE} is not UTF-8"))?;
    let access = Access::parse(text)?;
    if access.item != item {
        return Err(format!("{FILE} is item {}'s, not {item}'s", access.item));
    }
    Ok(access)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use retrofit_testfolder::TestFolder;

    use super::*;

    const OWNER: u64 = 76_561_198_000_000_001;
    const FRIEND: u64 = 76_561_198_000_000_042;
    const ITEM: u64 = 3_843_980_985;
    const ISSUED: u64 = 1_764_518_400;

    fn list() -> Access {
        Access::new(ITEM, ISSUED, vec![OWNER, FRIEND]).expect("a list")
    }

    #[test]
    fn a_list_reads_back_as_written_and_admits_its_members_only() {
        let access = list();
        assert_eq!(Access::parse(&access.to_text()), Ok(access.clone()));
        assert!(access.to_text().ends_with(
            "issued 1764518400\r\nmember 76561198000000001\r\nmember 76561198000000042\r\n"
        ));
        assert!(access.admits(OWNER) && access.admits(FRIEND));
        assert!(!access.admits(OWNER + 1));
    }

    #[test]
    fn a_list_that_is_not_one_xtask_writes_is_refused() {
        let good = list().to_text();
        let cases = [
            (good.replacen("# Who", "# who", 1), "header"),
            (good.replace("\r\n", "\n"), "header"),
            (good.trim_end().to_owned(), "header"),
            (
                good.replace("product retrofit", "product other"),
                "second line",
            ),
            (good.replace("issued ", "issued  "), "no 'issued' line"),
            (good.replace("item 3843980985\r\n", ""), "no 'item' line"),
            (
                good.replace("member 76561198000000042", "member +76561198000000042"),
                "no member line",
            ),
            (
                good.replace("member 76561198000000042", "expires 1"),
                "no member line",
            ),
            (
                good.replace("76561198000000042", "76561198000000001"),
                "twice",
            ),
            (good.replace("76561198000000042", "12345"), "no SteamID64"),
            (format!("{good}\r\n"), "no member line"),
            (
                good.replace(
                    "member 76561198000000001\r\nmember 76561198000000042\r\n",
                    "",
                ),
                "admits no one",
            ),
        ];
        for (text, expected) in cases {
            let error = Access::parse(&text).expect_err(&text);
            assert!(error.contains(expected), "{error:?} for {text:?}");
        }
        assert!(Access::new(ITEM, ISSUED, Vec::new()).is_err(), "no one");
        assert!(Access::new(0, ISSUED, vec![OWNER]).is_err(), "no item");
    }

    #[test]
    fn a_list_a_core_would_not_read_whole_is_refused_when_made() {
        // Each member line is 26 bytes ("member ", 17 digits and CRLF); the header lines take the rest.
        const LINE: usize = 26;
        let members = |count: usize| (0..count as u64).map(|index| OWNER + index).collect();
        let above = list().to_text().len() - 2 * LINE;
        let most = (MOST_BYTES - above) / LINE;
        let fits = Access::new(ITEM, ISSUED, members(most)).expect("the most that fits");
        assert!(fits.to_text().len() <= MOST_BYTES);
        let error = Access::new(ITEM, ISSUED, members(most + 1)).expect_err("one more");
        assert!(error.contains("a core reads"), "{error}");
    }

    #[test]
    fn the_list_is_read_only_signed() {
        let folder = TestFolder::new("access");
        let text = list().to_text();
        fs::write(folder.join(FILE), &text).expect("the list");
        let unsigned = read(&folder, ITEM);
        fs::write(folder.join(SIGNATURE_FILE), "00".repeat(64)).expect("a bad signature");
        let badly_signed = read(&folder, ITEM);
        fs::write(folder.join(FILE), vec![b'#'; MOST_BYTES + 1]).expect("a long list");
        let long = read(&folder, ITEM);
        assert!(unsigned.is_err_and(|why| why.starts_with(SIGNATURE_FILE)));
        assert!(badly_signed.is_err());
        assert!(long.is_err_and(|why| why.contains("longer than")));
    }

    #[cfg(feature = "test-key")]
    #[test]
    fn a_list_signed_under_the_key_reads_and_another_items_or_purposes_is_refused() {
        let folder = TestFolder::new("access-signed");
        let text = list().to_text();
        fs::write(folder.join(FILE), &text).expect("the list");
        fs::write(
            folder.join(SIGNATURE_FILE),
            verify::test_key::sign(Purpose::Access, text.as_bytes()),
        )
        .expect("its signature");
        let read_back = read(&folder, ITEM);
        let other_item = read(&folder, ITEM + 1);
        fs::write(
            folder.join(SIGNATURE_FILE),
            verify::test_key::sign(Purpose::Notice, text.as_bytes()),
        )
        .expect("a signature for another purpose");
        let other_purpose = read(&folder, ITEM);
        assert_eq!(read_back, Ok(list()));
        assert!(other_item.is_err_and(|why| why.contains("not 3843980986's")));
        assert!(other_purpose.is_err());
    }
}
