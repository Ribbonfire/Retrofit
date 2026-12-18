//! `retrofit-setup.exe`: Retrofit's one-click setup. It finds Scrap Mechanic through Steam (or takes
//! `--game <folder>`), shows what the game folder holds, and installs, updates or uninstalls Retrofit and
//! SM-DLL-Injector there.

#![windows_subsystem = "windows"]

mod action;
mod game_language;
mod pages;
mod payload;
mod shell;
mod steam_item;
mod subscription;
mod ui;
mod window;

use std::ffi::OsString;
use std::panic;
use std::path::PathBuf;
use std::ptr;

use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx,
};
use windows_sys::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};
use windows_sys::Win32::UI::Controls::{
    ICC_PROGRESS_CLASS, INITCOMMONCONTROLSEX, InitCommonControlsEx,
};

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    steam_item::answer_if_asked(&args);
    let controls = INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_PROGRESS_CLASS,
    };
    // SAFETY: plain calls with constant arguments, made first on the main thread. Later loads search System32 only,
    // the folder picker needs a single-threaded apartment, and the progress bar's class is registered before the
    // window makes one.
    unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
        CoInitializeEx(
            ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        InitCommonControlsEx(&controls);
    }
    let Some(game) = game_argument(&args) else {
        shell::error_box(USAGE);
        return;
    };
    // A panic before the window opens (while finding the game or reading its folder) is reported the same way as one
    // inside it.
    let outcome = panic::catch_unwind(|| window::run(game).map_err(|error| format!("{error:#}")))
        .unwrap_or_else(|payload| {
            Err(format!(
                "the setup stopped on an internal error: {}",
                ui::panic_message(payload.as_ref())
            ))
        });
    if let Err(message) = outcome {
        shell::error_box(&message);
    }
}

const USAGE: &str =
    "Run retrofit-setup.exe as it is, or with --game \"<the Scrap Mechanic folder>\".";

// `None` for arguments the setup does not understand. A folder given with `--game` is used as is, never swapped for
// the one Steam reports.
fn game_argument(args: &[OsString]) -> Option<Option<PathBuf>> {
    match args {
        [] => Some(None),
        [flag, folder] if flag == "--game" => Some(Some(PathBuf::from(folder))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &[&str]) -> Vec<OsString> {
        text.iter().map(Into::into).collect()
    }

    #[test]
    fn the_game_folder_follows_its_flag() {
        assert_eq!(
            game_argument(&args(&["--game", r"D:\Games\Scrap Mechanic"])),
            Some(Some(PathBuf::from(r"D:\Games\Scrap Mechanic")))
        );
        assert_eq!(game_argument(&args(&[])), Some(None));
    }

    #[test]
    fn a_flag_without_its_folder_or_any_other_argument_is_refused() {
        for given in [
            &["--game"][..],
            &["other"],
            &["--game", "a", "b"],
            &["a", "--game"],
        ] {
            assert_eq!(game_argument(&args(given)), None, "{given:?}");
        }
    }
}
