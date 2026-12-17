//! The Windows shell pieces the window uses: the folder picker, the administrator check and an elevated restart,
//! opening a web or Steam address, the clipboard, and an error box for when the window itself cannot open.

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::{mem, ptr};

use retrofit_update::disk;
use windows_sys::Win32::Foundation::{ERROR_CANCELLED, GlobalFree, HWND, MAX_PATH};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::UI::Shell::{
    BIF_NEWDIALOGSTYLE, BIF_NONEWFOLDERBUTTON, BIF_RETURNONLYFSDIRS, BROWSEINFOW, GPFIDL_DEFAULT,
    IsUserAnAdmin, SEE_MASK_NOASYNC, SHBrowseForFolderW, SHELLEXECUTEINFOW, SHGetPathFromIDListEx,
    ShellExecuteExW, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL,
};

pub const TITLE: &str = "Project Retrofit setup";
// The longest path Windows supports, with its terminator.
const PATH_LIMIT: usize = 32_768;

/// `text` as a terminated wide string.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The folder the player picks, or `None` if they cancel.
pub fn pick_folder(owner: HWND, title: &str) -> Option<PathBuf> {
    let title = wide(title);
    let mut name = [0u16; MAX_PATH as usize];
    let info = BROWSEINFOW {
        hwndOwner: owner,
        pszDisplayName: name.as_mut_ptr(),
        lpszTitle: title.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_NONEWFOLDERBUTTON,
        ..Default::default()
    };
    // SAFETY: the title and the name buffer outlive this modal call; main initialized COM single-threaded.
    let list = unsafe { SHBrowseForFolderW(&info) };
    if list.is_null() {
        return None;
    }
    // Room for the longest path Windows supports; SHGetPathFromIDListW stops at MAX_PATH.
    let mut path = vec![0u16; PATH_LIMIT];
    // SAFETY: `list` is the ID list just returned, and `path` holds the characters the call is told it may write.
    let found = unsafe {
        SHGetPathFromIDListEx(list, path.as_mut_ptr(), PATH_LIMIT as u32, GPFIDL_DEFAULT)
    } != 0;
    // SAFETY: the shell allocated `list` with the COM allocator; it is freed once, here.
    unsafe { CoTaskMemFree(list.cast()) };
    let end = path.iter().position(|&c| c == 0).unwrap_or(path.len());
    (found && end > 0).then(|| PathBuf::from(OsString::from_wide(&path[..end])))
}

pub fn is_administrator() -> bool {
    // SAFETY: a plain shell32 call with no arguments.
    unsafe { IsUserAnAdmin() != 0 }
}

/// Starts this setup again elevated, on `game`. Returns `false` if the player declines the UAC prompt.
pub fn restart_as_administrator(owner: HWND, game: &Path) -> io::Result<bool> {
    let exe = disk::wide(&std::env::current_exe()?);
    let parameters = game_argument(game)?;
    let verb = wide("runas");
    let mut info = SHELLEXECUTEINFOW {
        cbSize: mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        hwnd: owner,
        lpVerb: verb.as_ptr(),
        lpFile: exe.as_ptr(),
        lpParameters: parameters.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: every string the struct points to outlives the call; cbSize is the struct's own size.
    if unsafe { ShellExecuteExW(&mut info) } != 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_CANCELLED as i32) {
        Ok(false)
    } else {
        Err(error)
    }
}

// `--game "<folder>"` as a terminated wide string, quoted so the new process reads the folder back unchanged.
// Backslashes before the closing quote are doubled, or the last one would escape it (`D:\` can be a game folder too).
fn game_argument(game: &Path) -> io::Result<Vec<u16>> {
    let (quote, backslash) = (u16::from(b'"'), u16::from(b'\\'));
    let folder: Vec<u16> = game.as_os_str().encode_wide().collect();
    if folder.contains(&quote) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} holds a quote, which no folder name can", game.display()),
        ));
    }
    let trailing = folder.iter().rev().take_while(|&&c| c == backslash).count();
    let mut argument: Vec<u16> = "--game \"".encode_utf16().collect();
    argument.extend(&folder);
    argument.extend(std::iter::repeat_n(backslash, trailing));
    argument.extend([quote, 0]);
    Ok(argument)
}

/// Opens `url` in the player's browser, or in Steam when it is a `steam://` one.
pub fn open(owner: HWND, url: &str) {
    let (verb, url) = (wide("open"), wide(url));
    // SAFETY: terminated strings that outlive the call. A failure is ignored: the link is only a convenience.
    unsafe {
        ShellExecuteW(
            owner,
            verb.as_ptr(),
            url.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Puts `text` on the clipboard with Windows line breaks. If the clipboard is busy nothing happens, and the player can
/// press Ctrl+C again.
pub fn copy_text(owner: HWND, text: &str) {
    let units: Vec<u16> = text
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain([0])
        .collect();
    let bytes = units.len() * mem::size_of::<u16>();
    // SAFETY: the block is allocated for `bytes`, filled while locked and handed to the clipboard, which owns it from
    // then on; it is freed here only when the clipboard did not take it. The clipboard is opened and closed in this
    // call.
    unsafe {
        if OpenClipboard(owner) == 0 {
            return;
        }
        EmptyClipboard();
        let block = GlobalAlloc(GMEM_MOVEABLE, bytes);
        let target = if block.is_null() {
            ptr::null_mut()
        } else {
            GlobalLock(block).cast::<u16>()
        };
        if !target.is_null() {
            ptr::copy_nonoverlapping(units.as_ptr(), target, units.len());
            GlobalUnlock(block);
            if SetClipboardData(u32::from(CF_UNICODETEXT), block).is_null() {
                GlobalFree(block);
            }
        } else if !block.is_null() {
            GlobalFree(block);
        }
        CloseClipboard();
    }
}

/// A plain message box, for errors that come before or instead of the window.
pub fn error_box(text: &str) {
    let (text, title) = (wide(text), wide(TITLE));
    // SAFETY: terminated strings that outlive the modal call.
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::UI::Shell::CommandLineToArgvW;

    use super::*;

    // The arguments Windows reads from `setup.exe <parameters>`, as the restarted setup gets them. `parameters` ends
    // with its terminator.
    fn read_back(parameters: &[u16]) -> Vec<OsString> {
        assert_eq!(parameters.last(), Some(&0));
        let line: Vec<u16> = "setup.exe "
            .encode_utf16()
            .chain(parameters.iter().copied())
            .collect();
        let mut count = 0;
        // SAFETY: a terminated wide string; the array returned is freed once below.
        let argv = unsafe { CommandLineToArgvW(line.as_ptr(), &mut count) };
        assert!(!argv.is_null());
        let arguments = (0..usize::try_from(count).expect("a count"))
            .map(|at| {
                // SAFETY: the call returns `count` pointers to terminated strings.
                let argument = unsafe { *argv.add(at) };
                // SAFETY: every character up to the terminator is readable.
                let length = (0..)
                    .take_while(|&c| unsafe { *argument.add(c) } != 0)
                    .count();
                // SAFETY: `length` characters were just read.
                OsString::from_wide(unsafe { std::slice::from_raw_parts(argument, length) })
            })
            .collect();
        // SAFETY: the one block CommandLineToArgvW allocated.
        unsafe { LocalFree(argv.cast()) };
        arguments
    }

    #[test]
    fn the_game_folder_reaches_the_restarted_setup_unchanged() {
        for folder in [
            r"C:\Program Files (x86)\Steam\steamapps\common\Scrap Mechanic",
            r"D:\",
            r"E:\Games\SM \\",
            r"\\server\share\Scrap Mechanic",
        ] {
            let parameters = game_argument(Path::new(folder)).expect("quoted");
            let arguments = read_back(&parameters);
            assert_eq!(
                arguments[1..],
                [OsString::from("--game"), OsString::from(folder)]
            );
        }
        assert!(game_argument(Path::new(r#"D:\a" --other "b"#)).is_err());
    }
}
