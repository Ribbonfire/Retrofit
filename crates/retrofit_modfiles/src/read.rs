//! Whole-file reads with a size limit.

use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Reads the file at `path` inside `folder`, failing if it is larger than `limit` bytes.
pub fn inside(folder: &Path, path: &str, limit: u64) -> Result<Vec<u8>, String> {
    let (_, file) = crate::inside::find(folder, path)?;
    whole(File::open(file).map_err(|error| error.to_string())?, limit)
}

/// Reads all of `file`, failing past `limit` bytes. It never reads more than `limit + 1`, so a file that grows
/// while it is read still ends.
fn whole(file: impl Read, limit: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > limit {
        return Err(over(limit));
    }
    Ok(bytes)
}

/// The error for a file larger than `limit` bytes.
pub fn over(limit: u64) -> String {
    format!("it is over {}", size(limit))
}

/// Formats a limit in whole megabytes or kilobytes.
pub fn size(bytes: u64) -> String {
    if bytes >= 1 << 20 {
        format!("{} MB", bytes >> 20)
    } else {
        format!("{} KB", bytes >> 10)
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    #[test]
    fn a_file_is_read_to_one_byte_past_the_limit() {
        let mut endless = io::repeat(7).take(1 << 20);
        assert_eq!(
            whole(&mut endless, 1 << 10),
            Err("it is over 1 KB".to_owned())
        );
        assert_eq!(endless.limit(), (1 << 20) - (1 << 10) - 1);
        assert_eq!(whole(io::repeat(7).take(10), 10), Ok(vec![7; 10]));
    }

    #[test]
    fn a_limit_is_said_in_the_unit_it_is_set_in() {
        assert_eq!(over(256 << 10), "it is over 256 KB");
        assert_eq!(over(64 << 20), "it is over 64 MB");
    }
}
