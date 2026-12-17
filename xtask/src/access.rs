//! Builds the DEV item's access list (`retrofit_update::access`) from the maintainer's tester list.
//!
//! The tester list has one account per line: the SteamID64 first, anything after it a free-form note. Blank lines and
//! lines starting with `#` are skipped.
//!
//! ```text
//! # Who may run Retrofit's DEV builds.
//! 76561198000000001 maintainer
//! 76561198000000042 Tester1
//! ```
//!
//! A core refuses a list issued before the newest one it has accepted, so every list must carry a later issue time
//! than the one before it, even if the clock went back. The last issue time is kept next to the tester list, in
//! `<tester list>.issued`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use retrofit_update::access::Access;

/// Issues the access list for `item` from the tester list at `path`. The issue time is now, or one second after the
/// previous list if the clock is behind it, and is recorded before the list is returned.
pub fn issue(path: &Path, item: u64) -> Result<Access> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("{} unreadable", path.display()))?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("the clock is before 1970")?
        .as_secs();
    let ledger = ledger(path);
    let issued = next_issued(now, last_issued(&ledger)?);
    let access = Access::new(item, issued, members(&text)?).map_err(anyhow::Error::msg)?;
    std::fs::write(&ledger, format!("issued {issued}\n"))
        .with_context(|| format!("{} not written", ledger.display()))?;
    Ok(access)
}

fn ledger(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(OsString::from).unwrap_or_default();
    name.push(".issued");
    path.with_file_name(name)
}

// None before the first list. An unreadable record stops staging: guessing could issue a list older than one a tester
// already has.
fn last_issued(ledger: &Path) -> Result<Option<u64>> {
    let text = match std::fs::read_to_string(ledger) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => bail!("{} unreadable ({error})", ledger.display()),
    };
    match text
        .strip_prefix("issued ")
        .and_then(|rest| rest.trim_end().parse().ok())
    {
        Some(issued) => Ok(Some(issued)),
        None => bail!(
            "{} is not 'issued <seconds>': fix it to the last list's time, never lower",
            ledger.display()
        ),
    }
}

fn next_issued(now: u64, last: Option<u64>) -> u64 {
    match last {
        Some(last) if now <= last => last + 1,
        _ => now,
    }
}

// The SteamID64s in the tester list, in file order.
fn members(text: &str) -> Result<Vec<u64>> {
    let mut members = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let first = line.split_whitespace().next().unwrap_or_default();
        match first.parse() {
            Ok(id) if first.bytes().all(|byte| byte.is_ascii_digit()) => members.push(id),
            _ => bail!("line {}: '{first}' is no SteamID64", index + 1),
        }
    }
    Ok(members)
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    #[test]
    fn the_first_word_of_each_line_is_the_account_and_the_rest_a_note() {
        let text = "# who may run it\r\n\r\n76561198000000001 a maintainer\n  76561198000000042\tTester1  \n";
        assert_eq!(
            members(text).expect("read"),
            [76_561_198_000_000_001, 76_561_198_000_000_042]
        );
        let error = members("76561198000000001\n+76561198000000042 x\n")
            .expect_err("a sign")
            .to_string();
        assert_eq!(error, "line 2: '+76561198000000042' is no SteamID64");
        assert!(members("Tester1 76561198000000042").is_err());
    }

    #[test]
    fn a_list_with_no_one_or_someone_twice_is_refused() {
        let folder = TestFolder::new("access");
        let file = folder.join("testers.txt");
        std::fs::write(&file, "# no one yet\n").expect("written");
        let empty = issue(&file, 7);
        std::fs::write(&file, "76561198000000001 a\n76561198000000001 b\n").expect("written");
        let twice = issue(&file, 7);
        let recorded = folder.join("testers.txt.issued").exists();
        std::fs::write(&file, "76561198000000001 a\n").expect("written");
        let one = issue(&file, 7);
        assert!(empty.is_err_and(|error| error.to_string().contains("admits no one")));
        assert!(twice.is_err_and(|error| error.to_string().contains("twice")));
        assert!(!recorded, "a refused list records no time");
        let one = one.expect("a list");
        assert_eq!((one.item, one.members), (7, vec![76_561_198_000_000_001]));
        assert!(one.issued > 1_764_000_000, "issued now");
    }

    #[test]
    fn each_list_is_issued_after_the_last_whatever_the_clock_says() {
        assert_eq!(next_issued(100, None), 100);
        assert_eq!(next_issued(100, Some(50)), 100);
        assert_eq!(next_issued(100, Some(100)), 101);
        assert_eq!(next_issued(100, Some(500)), 501);
        let folder = TestFolder::new("issued");
        let file = folder.join("testers.txt");
        std::fs::write(&file, "76561198000000001 a\n").expect("written");
        let ledger = folder.join("testers.txt.issued");
        // A record ahead of the clock, as if the clock had been set back.
        let ahead = u64::MAX / 2;
        std::fs::write(&ledger, format!("issued {ahead}\n")).expect("a record");
        let after = issue(&file, 7).map(|list| list.issued);
        let again = issue(&file, 7).map(|list| list.issued);
        std::fs::write(&ledger, "issued soon\n").expect("a broken record");
        let broken = issue(&file, 7);
        assert_eq!(after.expect("a list"), ahead + 1);
        assert_eq!(again.expect("a list"), ahead + 2);
        assert!(broken.is_err_and(|error| error.to_string().contains("never lower")));
    }
}
