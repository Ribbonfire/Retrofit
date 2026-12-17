//! Signature checks for the three kinds of file [`Purpose`] names.
//!
//! Signatures are Ed25519 (RFC 8032) over the raw bytes, checked before anything in the file is parsed, and stored as
//! 128 hex digits: in a file of their own for a manifest or an access list, and as the last line of
//! README-TEST-BUILD.txt for the tester binding (`crate::tester`).
//!
//! The public key is compiled in, and the build's features choose it:
//! - `dev-key`: the maintainer's DEV key (`keys/dev.pub`; the private half never leaves the maintainer's machine), for
//!   builds bound to the closed DEV Workshop item;
//! - `test-key`: a key whose private half is public ([`test_key`]), for a local test feed and the tests. It is never
//!   shipped: xtask refuses a build that holds it;
//! - neither: a release, which takes the release keys from `keys/release.pub`, one per line: the key releases are
//!   signed with, and a backup kept off the signing machine, so a lost or stolen key can be replaced by a release the
//!   backup signs. With no key in the file a release refuses every manifest and installs nothing.
//!
//! With both features the DEV key wins.

use std::fmt;

use ed25519_dalek::{Signature, VerifyingKey};

/// The manifest signature's file name, on the feed and in the Workshop item.
pub const FILE: &str = "retrofit-update.txt.ed25519";
/// Read limit for a signature file.
pub const MOST_BYTES: usize = 1024;
/// A public key's length in bytes.
pub const KEY_BYTES: usize = 32;
/// A signature's length in bytes.
pub const SIGNATURE_BYTES: usize = 64;

/// The most keys a build carries: the release key and its backup.
pub const MOST_KEYS: usize = 2;

/// The public keys a build carries, the signing key first.
pub type Keys = [Option<[u8; KEY_BYTES]>; MOST_KEYS];

// The name errors use for this build's keys, and the keys themselves.
#[cfg(feature = "dev-key")]
const KEYS: (&str, Keys) = (
    "DEV",
    [Some(key(include_str!("../../../keys/dev.pub"))), None],
);
#[cfg(all(feature = "test-key", not(feature = "dev-key")))]
const KEYS: (&str, Keys) = (test_key::NAME, [Some(test_key::PUBLIC), None]);
#[cfg(not(any(feature = "test-key", feature = "dev-key")))]
const KEYS: (&str, Keys) = (
    "release",
    release_keys(
        include_str!("../../../keys/release.pub"),
        key(include_str!("../../../keys/dev.pub")),
    ),
);

/// This build's keys.
pub const CARRIED: Keys = KEYS.1;
/// Whether this build carries a key to verify with.
pub const CARRIES_KEY: bool = KEYS.1[0].is_some();
/// Whether that key is the open test key.
pub const UNDER_TEST_KEY: bool = cfg!(all(feature = "test-key", not(feature = "dev-key")));

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unverified(String);

impl fmt::Display for Unverified {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unverified {}

/// What a signature is for. Each purpose signs its own prefix ahead of the file's bytes, so a signature made for one
/// purpose never verifies for another, whatever the bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// The update manifest, [`crate::manifest::FILE`].
    Manifest,
    /// The tester binding in the setup's notice, [`crate::tester`].
    Notice,
    /// The accounts allowed to run the item's test builds, [`crate::access`].
    Access,
}

impl Purpose {
    /// The prefix signed ahead of the file for this purpose.
    pub const fn context(self) -> &'static [u8] {
        match self {
            Self::Manifest => b"retrofit-manifest-v1\0",
            Self::Notice => b"retrofit-notice-v1\0",
            Self::Access => b"retrofit-access-v1\0",
        }
    }

    /// The bytes a signature of `file` for this purpose covers.
    pub fn message(self, file: &[u8]) -> Vec<u8> {
        [self.context(), file].concat()
    }
}

/// Checks that `signature`, the contents of [`FILE`], signs `manifest` under a key this build carries.
pub fn check(manifest: &[u8], signature: &[u8]) -> Result<(), Unverified> {
    signed(Purpose::Manifest, FILE, manifest, signature)
}

/// Checks that `signature`, the contents of the file `name`, signs `file` for `purpose` under a key this build
/// carries.
pub fn signed(
    purpose: Purpose,
    name: &str,
    file: &[u8],
    signature: &[u8],
) -> Result<(), Unverified> {
    signed_by_one_of(&KEYS.1, KEYS.0, purpose, name, file, signature)
}

// `signed_by` with each of `keys` in turn until one passes.
fn signed_by_one_of(
    keys: &Keys,
    which: &str,
    purpose: Purpose,
    name: &str,
    file: &[u8],
    signature: &[u8],
) -> Result<(), Unverified> {
    let mut checked = Err(Unverified("this build carries no signature key".to_owned()));
    for key in keys.iter().flatten() {
        checked = signed_by(key, which, purpose, name, file, signature);
        if checked.is_ok() {
            break;
        }
    }
    checked
}

/// Checks that `signature`, the contents of the file `name`, signs `file` for `purpose` under `key`. `which` names the
/// key in the error.
pub fn signed_by(
    key: &[u8; KEY_BYTES],
    which: &str,
    purpose: Purpose,
    name: &str,
    file: &[u8],
    signature: &[u8],
) -> Result<(), Unverified> {
    if signature.len() > MOST_BYTES {
        return Err(Unverified(format!(
            "{name} is longer than {MOST_BYTES} bytes"
        )));
    }
    let bytes = from_hex::<SIGNATURE_BYTES>(signature.trim_ascii()).ok_or_else(|| {
        Unverified(format!(
            "{name} is no Ed25519 signature ({} hex digits)",
            2 * SIGNATURE_BYTES
        ))
    })?;
    let key = VerifyingKey::from_bytes(key)
        .map_err(|_| Unverified(format!("the {which} key is no Ed25519 public key")))?;
    key.verify_strict(&purpose.message(file), &Signature::from_bytes(&bytes))
        .map_err(|_| Unverified(format!("{name} does not sign this under the {which} key")))
}

/// Parses the public keys in `text`, one per line in the form [`key`] reads; blank lines are skipped. A `const fn`, so
/// a malformed key file fails the build.
pub const fn keys(text: &str) -> Keys {
    let text = text.as_bytes();
    let mut keys = [None; MOST_KEYS];
    let (mut found, mut start) = (0, 0);
    while start < text.len() {
        let (mut end, mut blank) = (start, true);
        while end < text.len() && text[end] != b'\n' {
            blank = blank && text[end].is_ascii_whitespace();
            end += 1;
        }
        if !blank {
            assert!(found < MOST_KEYS, "more keys than a build carries");
            keys[found] = Some(key_in(text, start, end));
            found += 1;
        }
        start = end + 1;
    }
    keys
}

// Parses the release keys. A key that is also the DEV or the test key, or a backup identical to the release key, fails
// the build.
#[cfg(any(test, not(any(feature = "test-key", feature = "dev-key"))))]
const fn release_keys(text: &str, dev: [u8; KEY_BYTES]) -> Keys {
    let keys = keys(text);
    let mut at = 0;
    while at < MOST_KEYS {
        if let Some(key) = &keys[at] {
            assert!(!same(key, &dev), "the DEV key signs no release");
            assert!(
                !same(key, &test_key::PUBLIC),
                "the open test key signs no release"
            );
        }
        at += 1;
    }
    if let [Some(first), Some(backup)] = &keys {
        assert!(!same(first, backup), "the backup is the release key itself");
    }
    keys
}

#[cfg(any(test, not(any(feature = "test-key", feature = "dev-key"))))]
const fn same(one: &[u8; KEY_BYTES], other: &[u8; KEY_BYTES]) -> bool {
    let mut at = 0;
    while at < KEY_BYTES {
        if one[at] != other[at] {
            return false;
        }
        at += 1;
    }
    true
}

/// Parses a public key: 64 hex digits, optionally surrounded by whitespace. A `const fn`, so a malformed key file fails
/// the build.
pub const fn key(text: &str) -> [u8; KEY_BYTES] {
    key_in(text.as_bytes(), 0, text.len())
}

const fn key_in(text: &[u8], mut start: usize, mut end: usize) -> [u8; KEY_BYTES] {
    while start < end && text[start].is_ascii_whitespace() {
        start += 1;
    }
    while end > start && text[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    assert!(end - start == 2 * KEY_BYTES, "a key is 64 hex digits");
    let mut key = [0; KEY_BYTES];
    let mut at = 0;
    while at < KEY_BYTES {
        let (Some(high), Some(low)) =
            (digit(text[start + 2 * at]), digit(text[start + 2 * at + 1]))
        else {
            panic!("a key is 64 hex digits");
        };
        key[at] = high << 4 | low;
        at += 1;
    }
    key
}

/// `bytes` as lowercase hex.
pub fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    bytes
        .iter()
        .flat_map(|byte| {
            [
                DIGITS[usize::from(byte >> 4)],
                DIGITS[usize::from(byte & 0xf)],
            ]
        })
        .map(char::from)
        .collect()
}

/// `N` bytes from exactly `2 * N` hex digits of either case.
pub fn from_hex<const N: usize>(text: &[u8]) -> Option<[u8; N]> {
    if text.len() != 2 * N {
        return None;
    }
    let mut bytes = [0; N];
    let (pairs, _) = text.as_chunks::<2>();
    for (byte, &[high, low]) in bytes.iter_mut().zip(pairs) {
        *byte = digit(high)? << 4 | digit(low)?;
    }
    Some(bytes)
}

const fn digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// The open test key. Its private half is public, so anyone can sign for a test build. The public half is defined in
/// every build configuration so that xtask can refuse a shipped file that contains it.
pub mod test_key {
    use super::KEY_BYTES;

    /// The name errors use for the test key. A build that verifies with it contains these words, and xtask searches
    /// for them because the key's own bytes may be split across instructions.
    pub const NAME: &str = "Retrofit open test";

    /// The public key of RFC 8032 section 7.1, TEST 1.
    pub const PUBLIC: [u8; KEY_BYTES] =
        super::key("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");

    /// The secret key of RFC 8032 section 7.1, TEST 1.
    #[cfg(any(test, feature = "test-key"))]
    const SECRET: [u8; KEY_BYTES] =
        super::key("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60");

    /// The signature file contents for `file` under the test key, for `purpose`.
    #[cfg(any(test, feature = "test-key"))]
    pub fn sign(purpose: super::Purpose, file: &[u8]) -> String {
        sign_raw(&purpose.message(file))
    }

    #[cfg(any(test, feature = "test-key"))]
    fn sign_raw(message: &[u8]) -> String {
        use ed25519_dalek::{Signer, SigningKey};
        super::to_hex(&SigningKey::from_bytes(&SECRET).sign(message).to_bytes())
    }

    #[cfg(test)]
    mod tests {
        use ed25519_dalek::SigningKey;

        use super::*;

        #[test]
        fn the_public_half_is_the_secret_halfs() {
            assert_eq!(
                SigningKey::from_bytes(&SECRET).verifying_key().to_bytes(),
                PUBLIC
            );
        }

        // RFC 8032 section 7.1, TEST 1: the empty message.
        #[test]
        fn it_signs_as_the_rfc_says() {
            assert_eq!(
                sign_raw(b""),
                "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &[u8] = b"product retrofit\r\nversion 0.4.1\r\n";

    fn check_test(message: &[u8], signature: &[u8]) -> Result<(), Unverified> {
        signed_by(
            &test_key::PUBLIC,
            "test",
            Purpose::Manifest,
            FILE,
            message,
            signature,
        )
    }

    #[test]
    fn a_signature_passes_with_or_without_a_line_end_and_in_either_case() {
        let signature = test_key::sign(Purpose::Manifest, MANIFEST);
        assert_eq!(check_test(MANIFEST, signature.as_bytes()), Ok(()));
        assert_eq!(
            check_test(MANIFEST, format!("{signature}\r\n").as_bytes()),
            Ok(())
        );
        assert_eq!(
            check_test(MANIFEST, signature.to_uppercase().as_bytes()),
            Ok(())
        );
    }

    #[test]
    fn a_changed_message_or_signature_is_refused() {
        let signature = test_key::sign(Purpose::Manifest, MANIFEST);
        let mut tampered = MANIFEST.to_vec();
        tampered[17] = b'5';
        assert_eq!(
            check_test(&tampered, signature.as_bytes()),
            Err(Unverified(format!(
                "{FILE} does not sign this under the test key"
            )))
        );
        let mut flipped = signature.clone().into_bytes();
        flipped[0] = if flipped[0] == b'0' { b'1' } else { b'0' };
        assert!(check_test(MANIFEST, &flipped).is_err());
    }

    #[test]
    fn a_signature_that_is_not_128_hex_digits_is_refused() {
        let signature = test_key::sign(Purpose::Manifest, MANIFEST);
        let expected = Err(Unverified(format!(
            "{FILE} is no Ed25519 signature (128 hex digits)"
        )));
        assert_eq!(check_test(MANIFEST, &signature.as_bytes()[1..]), expected);
        assert_eq!(check_test(MANIFEST, b""), expected);
        assert_eq!(
            check_test(
                MANIFEST,
                signature
                    .replacen(|c: char| c.is_ascii_digit(), "g", 1)
                    .as_bytes()
            ),
            expected
        );
    }

    #[test]
    fn another_keys_signature_is_refused() {
        let other = key("3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c");
        assert_eq!(
            signed_by(
                &other,
                "DEV",
                Purpose::Manifest,
                FILE,
                MANIFEST,
                test_key::sign(Purpose::Manifest, MANIFEST).as_bytes()
            ),
            Err(Unverified(format!(
                "{FILE} does not sign this under the DEV key"
            )))
        );
    }

    #[test]
    fn a_signature_holds_only_for_the_purpose_it_was_made_for() {
        let notice = test_key::sign(Purpose::Notice, MANIFEST);
        let check_notice = |signature: &str| {
            signed_by(
                &test_key::PUBLIC,
                "test",
                Purpose::Notice,
                FILE,
                MANIFEST,
                signature.as_bytes(),
            )
        };
        assert_eq!(check_notice(&notice), Ok(()));
        assert_eq!(
            check_notice(&test_key::sign(Purpose::Manifest, MANIFEST)),
            Err(Unverified(format!(
                "{FILE} does not sign this under the test key"
            )))
        );
        assert!(check_test(MANIFEST, notice.as_bytes()).is_err());
        assert_ne!(
            Purpose::Manifest.context(),
            Purpose::Notice.context(),
            "the prefixes differ"
        );
    }

    #[test]
    fn a_long_signature_is_refused_before_it_is_read() {
        let long = vec![b'0'; MOST_BYTES + 1];
        assert_eq!(
            check_test(MANIFEST, &long),
            Err(Unverified(format!(
                "{FILE} is longer than {MOST_BYTES} bytes"
            )))
        );
    }

    #[test]
    fn hex_goes_both_ways() {
        let bytes = [0x00, 0x7f, 0xa0, 0xff];
        assert_eq!(to_hex(&bytes), "007fa0ff");
        assert_eq!(from_hex::<4>(b"007FA0ff"), Some(bytes));
        assert_eq!(from_hex::<4>(b"007fa0f"), None);
        assert_eq!(from_hex::<4>(b"007fa0f "), None);
    }

    const OTHER: &str = "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c";

    #[test]
    fn either_key_of_a_build_signs_and_with_none_nothing_does() {
        let signature = test_key::sign(Purpose::Manifest, MANIFEST);
        let check_under = |keys: Keys| {
            signed_by_one_of(
                &keys,
                "release",
                Purpose::Manifest,
                FILE,
                MANIFEST,
                signature.as_bytes(),
            )
        };
        let other = key(OTHER);
        assert_eq!(check_under([Some(test_key::PUBLIC), Some(other)]), Ok(()));
        assert_eq!(check_under([Some(other), Some(test_key::PUBLIC)]), Ok(()));
        assert_eq!(
            check_under([Some(other), None]),
            Err(Unverified(format!(
                "{FILE} does not sign this under the release key"
            )))
        );
        assert_eq!(
            check_under([None, None]),
            Err(Unverified("this build carries no signature key".to_owned()))
        );
    }

    #[test]
    fn a_key_file_holds_up_to_two_keys_one_a_line() {
        let one = to_hex(&test_key::PUBLIC);
        assert_eq!(keys(""), [None, None]);
        assert_eq!(keys(" \r\n\n"), [None, None]);
        assert_eq!(keys(&format!("{one}\r\n")), [Some(test_key::PUBLIC), None]);
        assert_eq!(
            keys(&format!("{one}\r\n\r\n  {OTHER}")),
            [Some(test_key::PUBLIC), Some(key(OTHER))]
        );
    }

    #[test]
    #[should_panic(expected = "more keys than a build carries")]
    fn a_third_key_stops_the_build() {
        keys(&format!("{OTHER}\n{OTHER}\n{OTHER}\n"));
    }

    #[test]
    fn a_release_key_and_its_backup_are_two_keys_of_their_own() {
        let one = "11".repeat(KEY_BYTES);
        let dev = [0x22; KEY_BYTES];
        assert_eq!(release_keys("", dev), [None, None]);
        assert_eq!(
            release_keys(&format!("{one}\n{OTHER}\n"), dev),
            [Some([0x11; KEY_BYTES]), Some(key(OTHER))]
        );
    }

    #[test]
    #[should_panic(expected = "the DEV key signs no release")]
    fn the_dev_key_among_the_release_keys_stops_the_build() {
        release_keys(
            &format!("{}\n{OTHER}\n", "11".repeat(KEY_BYTES)),
            key(OTHER),
        );
    }

    #[test]
    #[should_panic(expected = "the open test key signs no release")]
    fn the_test_key_among_the_release_keys_stops_the_build() {
        release_keys(&to_hex(&test_key::PUBLIC), [0x22; KEY_BYTES]);
    }

    #[test]
    #[should_panic(expected = "the backup is the release key itself")]
    fn one_key_twice_is_no_backup() {
        release_keys(&format!("{OTHER}\n{OTHER}\n"), [0x22; KEY_BYTES]);
    }

    #[cfg(not(any(feature = "test-key", feature = "dev-key")))]
    #[test]
    fn a_release_build_refuses_what_the_open_test_key_signs() {
        assert!(
            check(
                MANIFEST,
                test_key::sign(Purpose::Manifest, MANIFEST).as_bytes()
            )
            .is_err()
        );
    }

    #[cfg(all(feature = "test-key", not(feature = "dev-key")))]
    #[test]
    fn a_test_build_checks_under_the_test_key() {
        assert_eq!(
            check(
                MANIFEST,
                test_key::sign(Purpose::Manifest, MANIFEST).as_bytes()
            ),
            Ok(())
        );
    }
}
