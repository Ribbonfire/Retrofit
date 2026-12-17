//! SHA-256 through the Windows CNG provider (bcrypt.dll), so the workspace needs no hashing crate.

use std::fmt::Write;
use std::{io, ptr};

use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};

const DIGEST_LEN: usize = 32;
/// A digest's length in hex digits.
pub const DIGEST_HEX: usize = 2 * DIGEST_LEN;

/// The digest of `data` in lowercase hex.
pub fn hex_digest(data: &[u8]) -> io::Result<String> {
    let len = u32::try_from(data.len()).map_err(|_| io::Error::other("more than 4 GiB to hash"))?;
    let mut digest = [0u8; DIGEST_LEN];
    // SAFETY: the SHA-256 pseudo-handle needs no open or close (Windows 10 and later), a plain hash takes no secret,
    // `data` holds `len` bytes and `digest` is exactly one digest long.
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            ptr::null(),
            0,
            data.as_ptr(),
            len,
            digest.as_mut_ptr(),
            DIGEST_LEN as u32,
        )
    };
    if status < 0 {
        return Err(io::Error::other(format!(
            "BCryptHash failed with NTSTATUS {:#010x}",
            status as u32
        )));
    }
    Ok(digest.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    }))
}

/// Whether `text` is a digest as [`hex_digest`] writes it.
pub fn is_hex_digest(text: &str) -> bool {
    text.len() == DIGEST_HEX && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    // The examples from FIPS 180-2.
    #[test]
    fn the_standard_vectors_hash_as_published() {
        assert_eq!(
            hex_digest(b"").expect("hashed"),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex_digest(b"abc").expect("hashed"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex_digest(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")
                .expect("hashed"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn only_lowercase_hex_of_the_digests_length_is_a_digest() {
        let digest = hex_digest(b"abc").expect("hashed");
        assert!(is_hex_digest(&digest));
        assert!(!is_hex_digest(&digest.to_uppercase()));
        assert!(!is_hex_digest(&digest[1..]));
        assert!(!is_hex_digest(&format!("{digest}0")));
        assert!(!is_hex_digest(&digest.replacen('b', "g", 1)));
    }
}
