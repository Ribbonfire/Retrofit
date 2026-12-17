//! Keeps Escape away from the game while the MODS panel is open.
//!
//! The game's window procedure (Main.cpp) queues raw keyboard input (`WM_INPUT`) and key messages for its InputManager,
//! and the main menu opens EXIT's "Are you sure?" on an Escape from that queue, so the Escape that closes the panel
//! would also ask to quit. A window procedure of ours is chained in front of the game's, as overlays do: it drops an
//! Escape pressed while the panel is open, and that key's release, and passes everything else through. The panel still
//! sees the key, since `keys::escape_down` reads the keyboard state.
//!
//! Every frame the panel reports that it is open, or that the Escape that closed it is still held (`take`); a report
//! lasts `HOLD_MS`. When the menu goes away (PLAY clicked with the panel open, say) the reports stop and Escape goes
//! back to the game.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows_sys::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTHEADER, RID_INPUT, RIM_TYPEKEYBOARD,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, EnumWindows, GWLP_WNDPROC, GetClassNameW,
    GetWindowThreadProcessId, RI_KEY_BREAK, SetWindowLongPtrW, WM_INPUT, WM_KEYDOWN, WM_KEYUP,
    WM_KILLFOCUS, WM_SYSKEYDOWN, WM_SYSKEYUP, WNDPROC,
};
use windows_sys::core::BOOL;

use crate::log;

/// The class the game registers for its window (`RegisterClassW` in Main.cpp).
const GAME_WINDOW_CLASS: &str = "CONTRAPTION_WINDOWS_CLASS";
/// How long one frame's `take(true)` keeps Escape with the panel.
const HOLD_MS: u64 = 500;
/// `WM_INPUT`'s `wParam` for input received while the window was in the foreground, the only kind the game reads.
const RIM_INPUT: usize = 0;

/// The game's window procedure, which gets every message ours does not drop.
static PREVIOUS: AtomicIsize = AtomicIsize::new(0);
/// The `GetTickCount64` time until which Escape belongs to the panel.
static UNTIL: AtomicU64 = AtomicU64::new(0);
/// Whether an Escape press was dropped, so its release must be dropped too. Raw input and key messages are tracked
/// separately.
static HELD_RAW: AtomicBool = AtomicBool::new(false);
static HELD_KEY: AtomicBool = AtomicBool::new(false);

/// Sets whether Escape belongs to the panel in this frame.
pub fn take(taking: bool) {
    // SAFETY: a plain Win32 query.
    let now = unsafe { GetTickCount64() };
    UNTIL.store(if taking { now + HOLD_MS } else { 0 }, Ordering::Relaxed);
}

/// Chains our procedure in front of the game window's and logs whether that worked.
///
/// # Safety
/// Called once, on the main thread.
pub unsafe fn install() {
    // SAFETY: the caller's contract.
    match unsafe { put_in() } {
        Ok(()) => log::line("mods panel: Escape stays with the panel while it is open"),
        Err(why) => log::line(&format!("mods panel: Escape also reaches the game, {why}")),
    }
}

/// Does the work of `install`, returning the reason on failure.
///
/// # Safety
/// As for `install`.
unsafe fn put_in() -> Result<(), String> {
    let window =
        game_window().ok_or("the game has no window of class CONTRAPTION_WINDOWS_CLASS")?;
    // SAFETY: the game's live window. Our procedure lives as long as the process, since Retrofit is never unloaded.
    let previous =
        unsafe { SetWindowLongPtrW(window, GWLP_WNDPROC, procedure as *const () as isize) };
    if previous == 0 {
        return Err("the game's window procedure could not be replaced".to_owned());
    }
    PREVIOUS.store(previous, Ordering::Relaxed);
    Ok(())
}

/// This process's top-level window of the game's class.
fn game_window() -> Option<HWND> {
    let mut found: HWND = std::ptr::null_mut();
    // SAFETY: the callback writes only `found`, which outlives the enumeration.
    unsafe { EnumWindows(Some(each_window), &raw mut found as LPARAM) };
    (!found.is_null()).then_some(found)
}

unsafe extern "system" fn each_window(window: HWND, found: LPARAM) -> BOOL {
    let mut process = 0;
    // SAFETY: a window handle from EnumWindows.
    unsafe { GetWindowThreadProcessId(window, &mut process) };
    if process != std::process::id() {
        return 1;
    }
    let mut class = [0u16; 64];
    // SAFETY: as above, with the buffer's real length.
    let length = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
    let length = usize::try_from(length).unwrap_or(0);
    if !String::from_utf16_lossy(&class[..length]).eq(GAME_WINDOW_CLASS) {
        return 1;
    }
    // SAFETY: `found` is the pointer `game_window` passed in.
    unsafe { (found as *mut HWND).write(window) };
    0
}

/// Our window procedure, in front of the game's: an Escape the panel takes goes no further. Must not panic.
unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: a plain Win32 query.
    let taking = unsafe { GetTickCount64() } < UNTIL.load(Ordering::Relaxed);
    match message {
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP if wparam == usize::from(VK_ESCAPE) => {
            let down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
            if drops(&HELD_KEY, down, taking) {
                return 0;
            }
        }
        WM_INPUT if wparam & 0xff == RIM_INPUT => {
            // SAFETY: the raw input handle carried by this WM_INPUT.
            if let Some(down) = unsafe { raw_escape(lparam as HRAWINPUT) }
                && drops(&HELD_RAW, down, taking)
            {
                // A dropped WM_INPUT still goes to DefWindowProc, which frees its data; the game's procedure does the
                // same.
                // SAFETY: this message, unchanged.
                return unsafe { DefWindowProcW(window, message, wparam, lparam) };
            }
        }
        // Any key released after this goes to another window, so forget the held state.
        WM_KILLFOCUS => {
            HELD_KEY.store(false, Ordering::Relaxed);
            HELD_RAW.store(false, Ordering::Relaxed);
        }
        _ => {}
    }
    let previous = PREVIOUS.load(Ordering::Relaxed);
    if previous == 0 {
        // SAFETY: as above.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    }
    // SAFETY: the game's procedure, as returned by SetWindowLongPtrW.
    let previous: WNDPROC = unsafe { std::mem::transmute::<isize, WNDPROC>(previous) };
    // SAFETY: the unchanged message, passed to the procedure it was meant for.
    unsafe { CallWindowProcW(previous, window, message, wparam, lparam) }
}

/// For an Escape in the raw input `input`, whether it is a press; `None` for other keys and devices.
///
/// # Safety
/// `input` is the handle of the WM_INPUT being handled.
unsafe fn raw_escape(input: HRAWINPUT) -> Option<bool> {
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    // SAFETY: the caller's contract; the buffer and its size are ours. Data larger than RAWINPUT (HID devices) is
    // refused with u32::MAX, and never comes from a keyboard.
    let read = unsafe {
        GetRawInputData(
            input,
            RID_INPUT,
            (&raw mut raw).cast(),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if read == u32::MAX || raw.header.dwType != RIM_TYPEKEYBOARD {
        return None;
    }
    // SAFETY: the header says this is keyboard input.
    let keyboard = unsafe { raw.data.keyboard };
    (keyboard.VKey == VK_ESCAPE).then_some(u32::from(keyboard.Flags) & RI_KEY_BREAK == 0)
}

/// Whether to drop an Escape press (`down`) or release, given whether the panel is `taking` Escape. `held` records a
/// dropped press. A press goes to whoever owns Escape now; its repeats and release follow the press.
fn drops(held: &AtomicBool, down: bool, taking: bool) -> bool {
    if down {
        let taking = taking || held.load(Ordering::Relaxed);
        held.store(taking, Ordering::Relaxed);
        taking
    } else {
        held.swap(false, Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_the_panel_takes_is_dropped_and_so_is_its_release_after_the_panel_closed() {
        let held = AtomicBool::new(false);
        assert!(drops(&held, true, true));
        assert!(drops(&held, false, false), "the release follows its press");
        assert!(!drops(&held, false, false), "a release is dropped once");
    }

    #[test]
    fn a_press_while_the_panel_is_closed_and_its_release_go_to_the_game() {
        let held = AtomicBool::new(false);
        assert!(!drops(&held, true, false));
        assert!(
            !drops(&held, false, true),
            "the game had the press, so it gets the release"
        );
    }

    #[test]
    fn a_press_the_panel_took_keeps_its_repeats_and_its_release() {
        let held = AtomicBool::new(false);
        assert!(drops(&held, true, true));
        assert!(drops(&held, true, false), "a repeat after the panel closed");
        assert!(drops(&held, false, false), "the release");
        assert!(!drops(&held, true, false), "the next press is the game's");
    }
}
