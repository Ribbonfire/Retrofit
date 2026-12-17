//! Tells the player in game why Play started nothing: the game's own OK popup over the editor, worded so a player can
//! act on it. English only, like the editors. The log carries the same message with details.

use std::ffi::CStr;
use std::sync::OnceLock;

use crate::hooks::game_popup::GamePopup;
use crate::log;

static POPUP: OnceLock<GamePopup> = OnceLock::new();

/// For a refusal caused by Retrofit or the game itself, which the player cannot fix.
pub const SEE_LOG: &CStr = c"Play could not start it. Retrofit's log, retrofit.log, says why.";

/// Sets the popup refusals are shown through; without one they only go to the log. Returns false if one is already
/// set.
pub fn set(popup: GamePopup) -> bool {
    POPUP.set(popup).is_ok()
}

/// Shows `words` over the editor.
///
/// # Safety
/// On the main thread, where the editors' own code asks for its popups; the game queues them (`game_popup`).
pub unsafe fn tell(words: &CStr) {
    let Some(popup) = POPUP.get() else {
        return;
    };
    // SAFETY: the caller's contract; the popup holds addresses discovery found in the loaded exe.
    if let Err(why) = unsafe { popup.say(words) } {
        log::line(&format!("editor play: not said in the game, {why}"));
    }
}

/// Whether the game shows `words` verbatim in its plain popup layout.
#[cfg(test)]
pub fn fits(words: &CStr) -> bool {
    let words = words.to_str().expect("UTF-8");
    !words.contains(['#', '{', '}', '\\']) && crate::notice::popup_words(words.to_owned()).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_own_words_fit_the_games_plain_popup() {
        assert!(fits(SEE_LOG));
        assert!(!fits(c"#{ERRMSG_TITLE_WARNING}"));
    }
}
