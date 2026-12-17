//! The crash marker, `retrofit.crash` in a version's folder (`DLLModules\Retrofit\<version>`), left by a fault in that
//! version's own code.
//!
//! On the next start the loader falls back to the previous version; when there is none, the marker keeps Retrofit off
//! at every start until the player deletes it. Either way a bug costs one crash, never a crash loop. The loader also
//! leaves the same file in the folder of a version it rolled back for another reason.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{self, Path};
use std::{mem, ptr};

use windows_sys::Wdk::Foundation::{NtClose, OBJECT_ATTRIBUTES};
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_NON_DIRECTORY_FILE, FILE_OVERWRITE_IF, FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile,
    NtWriteFile,
};
use windows_sys::Win32::Foundation::{
    HANDLE, NTSTATUS, OBJ_CASE_INSENSITIVE, STATUS_OBJECT_NAME_INVALID, UNICODE_STRING,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE, FILE_SHARE_READ,
};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

pub const FILE_NAME: &str = retrofit_update::layout::CRASH_MARKER_FILE;
// How many characters of the marker a log line repeats.
const SHOWN: usize = 300;
// Logged for an empty marker.
const NO_DETAILS: &str = "no details recorded";
// Appended to a marker once the main menu has been asked to report that it keeps Retrofit off. A new fault replaces
// the whole marker, so the player hears about each fault once.
const NOTICED: &str = "menu notice: tried for this marker";
// Win32 path prefixes and the NT object-manager prefix each one stands for.
const PREFIXES: [(&str, &str); 3] = [(r"\\?\", r"\??\"), (r"\\.\", r"\??\"), (r"\\", r"\??\UNC\")];
const DRIVE_PREFIX: &str = r"\??\";

/// The marker's path in the NT form ntdll takes (`\??\D:\...\retrofit.crash`), built before any fault. Writing the
/// marker then needs no path conversion, so it allocates nothing and takes no lock (neither the process heap, the PEB
/// nor the loader lock, any of which the faulting thread may hold).
pub struct MarkerPath {
    nt_path: Vec<u16>,
}

impl MarkerPath {
    /// The marker in `dir`, resolved against the current directory when `dir` is relative.
    pub fn in_dir(dir: &Path) -> Self {
        let file = dir.join(FILE_NAME);
        let absolute = path::absolute(&file).unwrap_or(file);
        Self {
            nt_path: nt_form(&absolute),
        }
    }

    /// Replaces the marker with `text` using three ntdll system calls on buffers built beforehand, which is safe
    /// inside an exception handler. None of them touches the thread's last-error value. On failure, returns the
    /// failing call's NTSTATUS.
    pub fn write(&self, text: &[u8]) -> Result<(), NTSTATUS> {
        let Ok(name_bytes) = u16::try_from(self.nt_path.len() * 2) else {
            return Err(STATUS_OBJECT_NAME_INVALID);
        };
        let name = UNICODE_STRING {
            Length: name_bytes,
            MaximumLength: name_bytes,
            Buffer: self.nt_path.as_ptr().cast_mut(),
        };
        let attributes = OBJECT_ATTRIBUTES {
            Length: mem::size_of::<OBJECT_ATTRIBUTES>() as u32,
            RootDirectory: ptr::null_mut(),
            ObjectName: &name,
            Attributes: OBJ_CASE_INSENSITIVE,
            SecurityDescriptor: ptr::null(),
            SecurityQualityOfService: ptr::null(),
        };
        let mut file: HANDLE = ptr::null_mut();
        let mut status = IO_STATUS_BLOCK::default();
        // SAFETY: every pointer is to a local or to `nt_path`, all alive for the call; ntdll only reads the name
        // (the Buffer field is typed mutable but never written). No extended attributes.
        let created = unsafe {
            NtCreateFile(
                &mut file,
                FILE_GENERIC_WRITE,
                &attributes,
                &mut status,
                ptr::null(),
                FILE_ATTRIBUTE_NORMAL,
                FILE_SHARE_READ,
                FILE_OVERWRITE_IF,
                FILE_SYNCHRONOUS_IO_NONALERT | FILE_NON_DIRECTORY_FILE,
                ptr::null(),
                0,
            )
        };
        if created < 0 {
            return Err(created);
        }
        let length = u32::try_from(text.len()).unwrap_or(u32::MAX);
        // SAFETY: `file` is open for synchronous writing, so the call returns when the write is done; `text`
        // holds at least `length` bytes. With no byte offset the write starts at the current position, which is the
        // start of the freshly truncated file.
        let written = unsafe {
            NtWriteFile(
                file,
                ptr::null_mut(),
                None,
                ptr::null(),
                &mut status,
                text.as_ptr().cast(),
                length,
                ptr::null(),
                ptr::null(),
            )
        };
        // SAFETY: the handle opened above, closed exactly once.
        unsafe { NtClose(file) };
        if written < 0 { Err(written) } else { Ok(()) }
    }
}

/// The first line of the marker in `dir`, cut to `SHOWN` characters; `None` when there is no marker.
pub fn left_in(dir: &Path) -> Option<String> {
    let path = dir.join(FILE_NAME);
    if !path.exists() {
        return None;
    }
    let text = std::fs::read(&path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_else(|error| format!("(unreadable: {error})"));
    let first = text.lines().next().unwrap_or("").trim();
    if first.is_empty() {
        return Some(NO_DETAILS.to_owned());
    }
    Some(first.chars().take(SHOWN).collect())
}

/// Whether `note_noticed` has marked the marker in `dir`.
pub fn noticed(dir: &Path) -> bool {
    std::fs::read(dir.join(FILE_NAME)).is_ok_and(|bytes| {
        String::from_utf8_lossy(&bytes)
            .lines()
            .any(|line| line.trim() == NOTICED)
    })
}

/// Appends the noticed line to the marker in `dir`, so the first line the log repeats is unchanged. Never creates a
/// marker where there is none.
pub fn note_noticed(dir: &Path) -> io::Result<()> {
    let mut marker = OpenOptions::new().append(true).open(dir.join(FILE_NAME))?;
    marker.write_all(format!("\r\n{NOTICED}\r\n").as_bytes())
}

// `path` in the NT namespace: `\??\` before a drive path, `\??\UNC\` for a share, and the Win32 `\\?\` and `\\.\`
// prefixes rewritten as `\??\`.
fn nt_form(path: &Path) -> Vec<u16> {
    let text: Vec<u16> = path.as_os_str().encode_wide().collect();
    for (win32, nt) in PREFIXES {
        let win32: Vec<u16> = win32.encode_utf16().collect();
        if let Some(rest) = text.strip_prefix(win32.as_slice()) {
            return nt.encode_utf16().chain(rest.iter().copied()).collect();
        }
    }
    DRIVE_PREFIX.encode_utf16().chain(text).collect()
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    fn nt(path: &str) -> String {
        String::from_utf16(&nt_form(Path::new(path))).expect("UTF-16 from a str")
    }

    #[test]
    fn drive_share_and_prefixed_paths_take_their_nt_form() {
        assert_eq!(
            nt(r"D:\Steam\Release\DLLModules\retrofit.crash"),
            r"\??\D:\Steam\Release\DLLModules\retrofit.crash"
        );
        assert_eq!(
            nt(r"\\server\games\DLLModules\retrofit.crash"),
            r"\??\UNC\server\games\DLLModules\retrofit.crash"
        );
        assert_eq!(
            nt(r"\\?\D:\long\retrofit.crash"),
            r"\??\D:\long\retrofit.crash"
        );
        assert_eq!(
            nt(r"\\.\D:\dev\retrofit.crash"),
            r"\??\D:\dev\retrofit.crash"
        );
    }

    #[test]
    fn a_written_marker_is_read_back_as_its_first_line() {
        let dir = TestFolder::new("marker");
        assert_eq!(left_in(&dir), None);
        let marker = MarkerPath::in_dir(&dir);
        marker
            .write(b"fault 0xc0000005 at retrofit_core.dll+0x10\r\nsecond line")
            .expect("written");
        assert_eq!(
            left_in(&dir).as_deref(),
            Some("fault 0xc0000005 at retrofit_core.dll+0x10")
        );
        marker.write(&[b'x'; 500]).expect("replaced");
        assert_eq!(left_in(&dir).map(|line| line.len()), Some(SHOWN));
        marker.write(b"").expect("emptied");
        assert_eq!(left_in(&dir).as_deref(), Some(NO_DETAILS));
    }

    #[test]
    fn a_noted_marker_keeps_its_first_line_and_a_new_fault_clears_the_note() {
        let dir = TestFolder::new("noticed");
        assert!(note_noticed(&dir).is_err(), "no marker is made");
        assert!(!dir.join(FILE_NAME).exists());
        assert!(!noticed(&dir));
        let marker = MarkerPath::in_dir(&dir);
        marker
            .write(b"fault 0xc0000005 at retrofit_core.dll+0x10")
            .expect("written");
        assert!(!noticed(&dir));
        note_noticed(&dir).expect("noted");
        assert!(noticed(&dir));
        assert_eq!(
            left_in(&dir).as_deref(),
            Some("fault 0xc0000005 at retrofit_core.dll+0x10")
        );
        marker
            .write(b"fault 0xc0000094 at retrofit_core.dll+0x20\r\n")
            .expect("replaced");
        assert!(!noticed(&dir), "a new fault is told again");
        marker.write(b"").expect("emptied");
        note_noticed(&dir).expect("noted");
        assert!(noticed(&dir));
        assert_eq!(left_in(&dir).as_deref(), Some(NO_DETAILS));
    }

    #[test]
    fn a_marker_in_a_missing_directory_fails_with_the_status() {
        let folder = TestFolder::new("missing");
        let dir = folder.join("not-there");
        let failed = MarkerPath::in_dir(&dir).write(b"x");
        assert!(matches!(failed, Err(status) if status < 0), "{failed:?}");
    }
}
