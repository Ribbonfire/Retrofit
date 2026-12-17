//! The single call from the loader into the core.
//!
//! The loader loads `retrofit_core.dll` and calls its `retrofit_start` export with a [`StartArgs`] while still inside
//! its own `DllMain` at process attach, so the core's start runs under the loader lock and must obey every rule that
//! applies there.

use std::ffi::{CStr, OsString};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::slice;

use crate::disk;

/// Bumped whenever [`StartArgs`] changes layout. A core handed a different number does not start.
pub const ABI: u32 = 1;
/// The core export the loader calls.
pub const START_SYMBOL: &CStr = c"retrofit_start";
// The longest Windows path in UTF-16 units; reading a path from the arguments stops there.
const LONGEST_PATH: usize = 32_768;

#[repr(C)]
pub struct StartArgs {
    pub abi: u32,
    /// `Release\DLLModules` as NUL-terminated UTF-16. Holds the settings and the log.
    pub modules_dir: *const u16,
    /// `DLLModules\Retrofit\<version>` as NUL-terminated UTF-16. Holds the crash marker and the trial count.
    pub version_dir: *const u16,
    /// The loader's decisions for the log, as UTF-8 lines.
    pub notes: *const u8,
    pub notes_len: usize,
}

/// The signature of `retrofit_start`.
pub type StartFn = unsafe extern "system" fn(args: *const StartArgs);

/// Loader side: owns the buffers a [`StartArgs`] points into.
pub struct StartBuffers {
    modules_dir: Vec<u16>,
    version_dir: Vec<u16>,
    notes: String,
}

impl StartBuffers {
    pub fn new(modules_dir: &Path, version_dir: &Path, notes: &[String]) -> Self {
        Self {
            modules_dir: disk::wide(modules_dir),
            version_dir: disk::wide(version_dir),
            notes: notes.join("\n"),
        }
    }

    /// Arguments pointing into `self`, valid for as long as `self` lives.
    pub fn args(&self) -> StartArgs {
        StartArgs {
            abi: ABI,
            modules_dir: self.modules_dir.as_ptr(),
            version_dir: self.version_dir.as_ptr(),
            notes: self.notes.as_ptr(),
            notes_len: self.notes.len(),
        }
    }
}

/// Core side: the decoded contents of a [`StartArgs`].
#[derive(Debug, PartialEq, Eq)]
pub struct Started {
    pub modules_dir: PathBuf,
    pub version_dir: PathBuf,
    pub notes: Vec<String>,
}

/// Arguments with an ABI number this core was not built for, or `None` when the pointer was null.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OtherAbi(pub Option<u32>);

impl Started {
    /// # Safety
    /// `args` is null or points to a [`StartArgs`] that, when its `abi` is [`ABI`], was made by
    /// [`StartBuffers::args`] from buffers alive for the call.
    pub unsafe fn read(args: *const StartArgs) -> Result<Self, OtherAbi> {
        // SAFETY: the caller guarantees null or a live StartArgs, and only `abi` is read before it is checked.
        let args = unsafe { args.as_ref() }.ok_or(OtherAbi(None))?;
        if args.abi != ABI {
            return Err(OtherAbi(Some(args.abi)));
        }
        // SAFETY: with a matching ABI the pointers come from live StartBuffers: two NUL-terminated paths and
        // `notes_len` bytes.
        let (modules_dir, version_dir, notes) = unsafe {
            (
                path_from_wide(args.modules_dir),
                path_from_wide(args.version_dir),
                slice::from_raw_parts(args.notes, args.notes_len),
            )
        };
        Ok(Self {
            modules_dir,
            version_dir,
            notes: String::from_utf8_lossy(notes)
                .lines()
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect(),
        })
    }
}

/// # Safety
/// `wide` points to UTF-16 units readable up to a NUL or [`LONGEST_PATH`] units, whichever comes first.
unsafe fn path_from_wide(wide: *const u16) -> PathBuf {
    let mut len = 0;
    // SAFETY: the caller guarantees that every unit up to the NUL or the limit is readable.
    while len < LONGEST_PATH && unsafe { *wide.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: these are the `len` units the loop just read.
    let units = unsafe { slice::from_raw_parts(wide, len) };
    PathBuf::from(OsString::from_wide(units))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_core_reads_what_the_loader_passed() {
        let modules = Path::new(r"D:\Steam\Scrap Mechanic\Release\DLLModules");
        let version = Path::new(r"D:\Steam\Scrap Mechanic\Release\DLLModules\Retrofit\0.4.1");
        let notes = [
            "loader: 0.4.1 took a try, 2 left".to_owned(),
            "second".to_owned(),
        ];
        let buffers = StartBuffers::new(modules, version, &notes);
        let args = buffers.args();
        // SAFETY: the arguments point into `buffers`, which outlives the call.
        let started = unsafe { Started::read(&args) };
        assert_eq!(
            started,
            Ok(Started {
                modules_dir: modules.to_path_buf(),
                version_dir: version.to_path_buf(),
                notes: notes.to_vec(),
            })
        );
    }

    #[test]
    fn arguments_of_another_shape_are_refused_before_any_pointer_is_read() {
        let args = StartArgs {
            abi: ABI + 1,
            modules_dir: std::ptr::null(),
            version_dir: std::ptr::null(),
            notes: std::ptr::null(),
            notes_len: usize::MAX,
        };
        // SAFETY: only `abi` is read for another ABI; the null pointers are never touched.
        let other = unsafe { Started::read(&args) };
        assert_eq!(other, Err(OtherAbi(Some(ABI + 1))));
        // SAFETY: null is a valid argument.
        let none = unsafe { Started::read(std::ptr::null()) };
        assert_eq!(none, Err(OtherAbi(None)));
    }
}
