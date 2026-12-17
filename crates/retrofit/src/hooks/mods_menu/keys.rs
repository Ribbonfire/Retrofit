//! Reads Escape from the keyboard state on each menu frame. MyGUI's key events would need a delegate (see
//! `mygui::clicks` for why there is none). The game's window must have focus, so a key pressed in another program is
//! ignored.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// The `GetAsyncKeyState` bit for a key that is currently down.
const DOWN: i16 = i16::MIN;

/// Whether Escape is down while a window of this process has focus.
pub fn escape_down() -> bool {
    // SAFETY: plain Win32 queries; the only pointer is to a local for the process id.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return false;
        }
        let mut process = 0;
        GetWindowThreadProcessId(window, &mut process);
        process == std::process::id() && GetAsyncKeyState(i32::from(VK_ESCAPE)) & DOWN != 0
    }
}

/// Turns a key's per-frame state into presses, counting each press once.
#[derive(Debug, Default)]
pub struct Presses {
    down: bool,
}

impl Presses {
    /// Whether the key was pressed since the last frame, given whether it is `down` now.
    pub fn pressed(&mut self, down: bool) -> bool {
        let pressed = down && !self.down;
        self.down = down;
        pressed
    }

    /// Whether the key was down at the last frame.
    pub fn is_down(&self) -> bool {
        self.down
    }

    /// Marks a frame in which the key belongs to someone else. A press made now is not counted later either; the
    /// key has to be released first.
    pub fn look_away(&mut self) {
        self.down = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_key_is_one_press_and_a_release_arms_the_next() {
        let mut presses = Presses::default();
        let frames = [false, true, true, false, true, false, false];
        let pressed: Vec<bool> = frames.iter().map(|&down| presses.pressed(down)).collect();
        assert_eq!(pressed, [false, true, false, false, true, false, false]);
    }

    #[test]
    fn a_press_while_looking_away_is_never_counted_and_the_next_one_is() {
        let mut presses = Presses::default();
        presses.look_away();
        assert!(!presses.pressed(true), "still held from then");
        assert!(!presses.pressed(false));
        assert!(presses.pressed(true));
    }
}
