use std::ffi::c_void;
use std::sync::Mutex;

use super::fake::{FakeGame, press_ok};
use super::*;

/// The titles and messages the fake popup was asked to show.
static SAID: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

unsafe extern "C-unwind" fn said(
    _manager: *mut c_void,
    title: *const MsvcString,
    message: *const MsvcString,
    _force_dynamic: bool,
    on_ok: *const PlainFunction,
) {
    // SAFETY: what `ask` passes: two live strings and a live function.
    unsafe {
        let text =
            |string: *const MsvcString| String::from_utf8_lossy((*string).bytes()).into_owned();
        SAID.lock()
            .expect("unpoisoned")
            .push((text(title), text(message)));
        press_ok(on_ok);
    }
}

// The only test that calls the fake popup, so SAID has a single user.
#[test]
fn it_says_a_message_only_through_the_games_own_popup() {
    let mut game = FakeGame::with_ok(said);
    let object = *game.instance;
    let popup = game.popup();
    // SAFETY: the fake game's live cells and objects, on this thread.
    let say = |popup: &GamePopup| unsafe { popup.say(c"Play starts nothing.") };

    *game.instance = 0;
    assert_eq!(
        say(&popup),
        Err("the game has no PopUpManager yet".to_owned())
    );
    *game.instance = object;
    let other_class = GamePopup {
        manager_vtable: popup.manager_vtable + 8,
        ..game.popup()
    };
    let refused = say(&other_class);
    assert!(
        refused
            .as_ref()
            .is_err_and(|why| why.contains("not its class's")),
        "{refused:?}"
    );
    let hooked = GamePopup {
        ok_popup: popup.ok_popup + 1,
        ..game.popup()
    };
    let refused = say(&hooked);
    assert!(
        refused
            .as_ref()
            .is_err_and(|why| why.contains("another module hooked it")),
        "{refused:?}"
    );
    assert!(SAID.lock().expect("unpoisoned").is_empty());

    assert_eq!(say(&popup), Ok(()));
    assert_eq!(
        *SAID.lock().expect("unpoisoned"),
        [(
            "#{ERRMSG_TITLE_WARNING}".to_owned(),
            "Play starts nothing.".to_owned()
        )]
    );
}
