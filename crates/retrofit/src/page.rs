//! Retrofit's page, which a new-version notice offers to open through the game's YES/NO popup (`hooks::popup`). It is
//! the Workshop page of the item this build is bound to, and opens in the Steam overlay, as the MODS panel opens a
//! Workshop page, or in the player's browser while the overlay is off.

use std::ptr;

use retrofit_ugc::steam::{Steam, item_url};
use retrofit_update::workshop;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::steam::ugc::GameSteam;

/// The page's URL, or `None` for a build bound to no Workshop item (a development build).
pub fn url() -> Option<String> {
    workshop::ITEM.map(item_url)
}

/// Opens the page. Called on the game's thread; returns a log line saying where the page opened.
pub fn open() -> String {
    let Some(url) = url() else {
        return "page: none, this build is bound to no Workshop item".to_owned();
    };
    match GameSteam::find() {
        Ok(mut steam) => {
            if steam.overlay_enabled() {
                steam.open_page(&url);
                format!("page: {url} opened in the Steam overlay")
            } else {
                browse(&url, "the Steam overlay is off")
            }
        }
        Err(why) => browse(&url, &why),
    }
}

// Opens `url` in the player's browser.
fn browse(url: &str, why: &str) -> String {
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (verb, target) = (wide("open"), wide(url));
    // SAFETY: NUL-terminated strings that outlive the call, and no owner window. A result above 32 means success.
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result > 32 {
        format!("page: {url} opened in the browser, {why}")
    } else {
        format!("page: {url} not opened, {why}, and Windows refused the browser ({result})")
    }
}
