//! Binds a DEV build to the one Steam account it was made for.
//!
//! The setup's test notice ([`test_build::FILE`]) ends in a record of the Workshop item and the account, followed by
//! a signature under the maintainer's DEV key. The signature covers everything above it, including the notice text and
//! the recipient's name:
//!
//! ```text
//! <the notice test_build::readme writes>
//!
//! product retrofit
//! item 3843980985
//! steam_id 76561198000000001
//! signature <128 hex digits>
//! ```
//!
//! The core verifies the notice at startup and compares the account with Steam's once the main menu is up. Only the
//! holder of the DEV key can produce a notice, so running a build on another account takes a patched binary. The
//! notice belongs to the setup, so core updates delivered through the Workshop item leave it in place. An editor that
//! adds a byte-order mark or turns CRLF into LF does not break it: the check undoes both before verifying.

use crate::test_build;
use crate::verify::{self, Purpose};

const PRODUCT: &str = "product retrofit";
const SIGNATURE_LINE: &[u8] = b"\r\nsignature ";

/// The person a test build was made for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tester {
    /// The name shown on the notice's first line and in the main menu.
    pub name: String,
    /// The Workshop item the build is bound to.
    pub item: u64,
    /// The only Steam account the build runs on.
    pub steam_id: u64,
}

/// Builds the notice for `name` on account `steam_id`, bound to `item`, up to but not including the signature line.
/// These are the bytes the DEV key signs.
pub fn unsigned(name: &str, item: u64, steam_id: u64) -> Result<String, String> {
    if name.is_empty() || test_build::shown_name(name) != name {
        return Err(format!(
            "{name:?} is no name the setup and the menu show as it is: 1 to {} characters, no control characters, \
             no #, no space at either end",
            test_build::MOST_NAME_CHARS
        ));
    }
    if !is_individual(steam_id) {
        return Err(format!("{steam_id} is no SteamID64 of a person's account"));
    }
    if item == 0 {
        return Err("item 0 is no Workshop item".to_owned());
    }
    Ok(format!(
        "{}\r\n{PRODUCT}\r\nitem {item}\r\nsteam_id {steam_id}\r\n",
        test_build::readme(name)
    ))
}

/// Appends `signature` (hex) to an `unsigned` notice as its last line.
pub fn signed(unsigned: &str, signature: &str) -> String {
    format!("{unsigned}signature {signature}\r\n")
}

/// Verifies a notice against the key compiled into this build and returns the tester it names.
pub fn check(bytes: &[u8]) -> Result<Tester, String> {
    check_under(bytes, |file, message, signature| {
        verify::signed(Purpose::Notice, file, message, signature)
    })
}

fn check_under(
    bytes: &[u8],
    signed: impl FnOnce(&str, &[u8], &[u8]) -> Result<(), verify::Unverified>,
) -> Result<Tester, String> {
    let file = test_build::FILE;
    if bytes.len() > test_build::MOST_BYTES {
        return Err(format!(
            "{file} is longer than {} bytes",
            test_build::MOST_BYTES
        ));
    }
    let bytes = &canonical(bytes);
    let Some(at) = bytes
        .windows(SIGNATURE_LINE.len())
        .rposition(|window| window == SIGNATURE_LINE)
    else {
        return Err(format!("{file} has no signature line"));
    };
    let (message, line) = bytes.split_at(at + 2);
    let Some(signature) = line[SIGNATURE_LINE.len() - 2..].strip_suffix(b"\r\n") else {
        return Err(format!("{file}'s signature line does not end the file"));
    };
    signed(file, message, signature).map_err(|error| error.to_string())?;
    let text = std::str::from_utf8(message).map_err(|_| format!("{file} is not UTF-8"))?;
    parse(text).ok_or_else(|| format!("{file} is signed but its record does not read"))
}

// Undoes what a text editor may do to the notice on save: strips a UTF-8 byte-order mark and turns bare LF back into
// CRLF, so the bytes match what `unsigned` produced.
fn canonical(bytes: &[u8]) -> Vec<u8> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut text = Vec::with_capacity(bytes.len() + bytes.len() / 16);
    for (index, &byte) in bytes.iter().enumerate() {
        if byte == b'\n' && (index == 0 || bytes[index - 1] != b'\r') {
            text.push(b'\r');
        }
        text.push(byte);
    }
    text
}

// Reads the name from the first line and the three record lines from the end of the signed text.
fn parse(text: &str) -> Option<Tester> {
    let mut lines = text.strip_suffix("\r\n")?.rsplit("\r\n");
    let steam_id = number(lines.next()?.strip_prefix("steam_id ")?)?;
    let item = number(lines.next()?.strip_prefix("item ")?)?;
    (lines.next()? == PRODUCT).then_some(())?;
    let name = test_build::recipient(text)?;
    (is_individual(steam_id) && item != 0).then_some(Tester {
        name,
        item,
        steam_id,
    })
}

// Plain decimal: no sign, no leading zero.
pub(crate) fn number(text: &str) -> Option<u64> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    (digits && !text.starts_with('0'))
        .then(|| text.parse().ok())
        .flatten()
}

/// Whether `steam_id` is a SteamID64 of an individual account: universe Public, type Individual, desktop instance and
/// a non-zero account number.
pub fn is_individual(steam_id: u64) -> bool {
    steam_id >> 56 == 1
        && (steam_id >> 52) & 0xf == 1
        && (steam_id >> 32) & 0xf_ffff == 1
        && steam_id & 0xffff_ffff != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM: u64 = 3_843_980_985;
    const ACCOUNT: u64 = 76_561_198_000_000_077;

    fn notice(name: &str, item: u64, steam_id: u64) -> String {
        let unsigned = unsigned(name, item, steam_id).expect("a valid tester");
        signed(
            &unsigned,
            &verify::test_key::sign(Purpose::Notice, unsigned.as_bytes()),
        )
    }

    // `check` against the test key, so the tests can sign regardless of which key the build carries.
    fn check_test(bytes: &[u8]) -> Result<Tester, String> {
        check_under(bytes, |file, message, signature| {
            verify::signed_by(
                &verify::test_key::PUBLIC,
                "test",
                Purpose::Notice,
                file,
                message,
                signature,
            )
        })
    }

    #[test]
    fn a_signed_notice_reads_back_its_tester_and_stays_a_notice() {
        let text = notice("Тестер", ITEM, ACCOUNT);
        assert!(text.starts_with("Retrofit test build for Тестер\r\n"));
        assert!(text.len() < test_build::MOST_BYTES);
        assert_eq!(test_build::recipient(&text).as_deref(), Some("Тестер"));
        assert_eq!(
            check_test(text.as_bytes()),
            Ok(Tester {
                name: "Тестер".to_owned(),
                item: ITEM,
                steam_id: ACCOUNT,
            })
        );
    }

    #[test]
    fn a_notice_saved_with_a_byte_order_mark_or_bare_line_feeds_still_reads() {
        let text = notice("Ann", ITEM, ACCOUNT);
        assert_eq!(
            canonical(text.as_bytes()),
            text.as_bytes(),
            "already canonical"
        );
        let tester = check_test(text.as_bytes());
        assert!(tester.is_ok(), "{tester:?}");
        let mut marked = b"\xef\xbb\xbf".to_vec();
        marked.extend(text.as_bytes());
        assert_eq!(check_test(&marked), tester);
        assert_eq!(check_test(text.replace("\r\n", "\n").as_bytes()), tester);
        let mut both = b"\xef\xbb\xbf".to_vec();
        both.extend(text.replace("\r\n", "\n").as_bytes());
        assert_eq!(check_test(&both), tester);
    }

    #[test]
    fn a_changed_name_account_or_item_breaks_the_signature() {
        let text = notice("Ann", ITEM, ACCOUNT);
        for (from, to) in [
            ("build for Ann", "build for Bob"),
            ("steam_id 76561198000000077", "steam_id 76561198000000078"),
            ("item 3843980985", "item 3843980986"),
            ("made for Ann alone", "made for Bob alone"),
        ] {
            let changed = text.replace(from, to);
            assert_ne!(changed, text, "{from}");
            let refused = check_test(changed.as_bytes()).expect_err("refused");
            assert!(refused.contains("does not sign"), "{from}: {refused}");
        }
    }

    #[test]
    fn a_notice_without_a_good_signature_line_is_refused() {
        let text = notice("Ann", ITEM, ACCOUNT);
        let unsigned = unsigned("Ann", ITEM, ACCOUNT).expect("valid");
        assert_eq!(
            check(unsigned.as_bytes()).map(|_| ()),
            Err(format!("{} has no signature line", test_build::FILE))
        );
        let cut = &text.as_bytes()[..text.len() - 2];
        assert_eq!(
            check(cut).map(|_| ()),
            Err(format!(
                "{}'s signature line does not end the file",
                test_build::FILE
            ))
        );
        let long = format!("{}{text}", " ".repeat(test_build::MOST_BYTES));
        assert!(
            check(long.as_bytes())
                .expect_err("refused")
                .contains("longer than")
        );
    }

    #[test]
    fn only_a_showable_name_a_persons_account_and_an_item_make_a_notice() {
        for name in [
            "",
            " Ann",
            "Ann ",
            "A#nn",
            "A\nnn",
            &"n".repeat(test_build::MOST_NAME_CHARS + 1),
        ] {
            assert!(unsigned(name, ITEM, ACCOUNT).is_err(), "{name:?}");
        }
        assert!(unsigned(&"n".repeat(test_build::MOST_NAME_CHARS), ITEM, ACCOUNT).is_ok());
        for account in [
            0,
            1,
            76_561_197_960_265_728,
            103_582_791_429_521_408,
            ACCOUNT + (1 << 32),
        ] {
            assert!(unsigned("Ann", ITEM, account).is_err(), "{account}");
        }
        assert!(unsigned("Ann", 0, ACCOUNT).is_err());
    }

    #[test]
    fn a_persons_account_is_told_from_other_steam_ids() {
        assert!(is_individual(76_561_198_000_000_001));
        assert!(is_individual(76_561_197_960_265_729));
        assert!(!is_individual(76_561_197_960_265_728), "account number 0");
        assert!(!is_individual(103_582_791_429_521_408), "a group");
        assert!(!is_individual(ACCOUNT & 0xffff_ffff), "no universe");
    }

    #[test]
    fn numbers_are_plain_decimal() {
        assert_eq!(number("3843980985"), Some(ITEM));
        for wrong in [
            "",
            "0",
            "01",
            "+1",
            " 1",
            "1 ",
            "1e3",
            "18446744073709551616",
        ] {
            assert_eq!(number(wrong), None, "{wrong:?}");
        }
    }

    #[cfg(not(any(feature = "test-key", feature = "dev-key")))]
    #[test]
    fn a_release_refuses_a_notice_the_open_test_key_signs() {
        let text = notice("Ann", ITEM, ACCOUNT);
        assert!(check(text.as_bytes()).is_err());
    }

    #[cfg(all(feature = "test-key", not(feature = "dev-key")))]
    #[test]
    fn a_test_build_checks_a_notice_under_the_test_key() {
        let text = notice("Ann", ITEM, ACCOUNT);
        assert_eq!(
            check(text.as_bytes()).map(|tester| tester.steam_id),
            Ok(ACCOUNT)
        );
    }
}
