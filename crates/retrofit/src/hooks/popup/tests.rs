use std::path::Path;
use std::sync::atomic::AtomicU64;

use retrofit_testfolder::TestFolder;

use super::*;
use crate::hooks::game_popup::fake::{FakeGame, press_ok};
use crate::hooks::msvc::{MsvcString, PlainFunction};
use crate::hooks::outbox::{Shown, Waits};

fn breadcrumb_text(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

/// What the fake OK popup received, and whether the breadcrumb already existed when it was called.
#[derive(Debug, PartialEq, Eq)]
struct Seen {
    manager: usize,
    title: Vec<u8>,
    message: Vec<u8>,
    force_dynamic: bool,
    breadcrumb_there: bool,
}

static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
static SEEN_BREADCRUMB: Mutex<Option<PathBuf>> = Mutex::new(None);
static THEN_CALLS: AtomicU32 = AtomicU32::new(0);

fn counted_then() {
    THEN_CALLS.fetch_add(1, Ordering::Relaxed);
}

// Handles its arguments like the game's OK popup: both strings are copied and `on_ok` is called through `press_ok`.
unsafe extern "C-unwind" fn fake_ok(
    manager: *mut c_void,
    title: *const MsvcString,
    message: *const MsvcString,
    force_dynamic: bool,
    on_ok: *const PlainFunction,
) {
    let breadcrumb_there = SEEN_BREADCRUMB
        .lock()
        .expect("unpoisoned")
        .as_deref()
        .is_some_and(Path::is_file);
    // SAFETY: `ask` passes two live strings and a live function.
    unsafe {
        press_ok(on_ok);
        *SEEN.lock().expect("unpoisoned") = Some(Seen {
            manager: manager as usize,
            title: (*title).bytes().to_vec(),
            message: (*message).bytes().to_vec(),
            force_dynamic,
            breadcrumb_there,
        });
    }
}

static UNREACHED_CALLS: AtomicU32 = AtomicU32::new(0);

unsafe extern "C-unwind" fn unreached_ok(
    _manager: *mut c_void,
    _title: *const MsvcString,
    _message: *const MsvcString,
    _force_dynamic: bool,
    _on_ok: *const PlainFunction,
) {
    UNREACHED_CALLS.fetch_add(1, Ordering::Relaxed);
}

fn plain(words: &CStr) -> Message {
    Message {
        popup: words.to_owned(),
        question: None,
        alert: None,
        shown: None,
    }
}

fn asking(words: &CStr, question: &CStr) -> Message {
    Message {
        question: Some(question.to_owned()),
        ..plain(words)
    }
}

fn unreached_yes() {
    panic!("an OK popup has no YES");
}

fn popup(game: &FakeGame, breadcrumb: PathBuf) -> Popup {
    Popup {
        game: game.popup(),
        breadcrumb,
    }
}

// Only this test uses the fake OK popup, so SEEN, SEEN_BREADCRUMB and THEN_CALLS are not shared.
#[test]
fn the_popup_goes_through_the_managers_ok_with_its_breadcrumb_left_first_and_its_ok_calling_back() {
    let game = FakeGame::with_ok(fake_ok);
    let folder = TestFolder::new("popup-asked");
    let path = folder.join("popup.notice");
    *SEEN_BREADCRUMB.lock().expect("unpoisoned") = Some(path.clone());
    let popup = popup(&game, path.clone());
    // SAFETY: the fake game's live cells and objects, on this thread.
    let manager = unsafe { popup.game.manager() }.expect("a manager");
    assert_eq!(manager as usize, game.object.as_ptr() as usize);
    // SAFETY: as above.
    let ok = unsafe { popup.game.of(manager) }.expect("the game's OK popup");
    // SAFETY: as above.
    let asked = unsafe {
        popup.ask(
            manager,
            ok,
            &plain(c"Retrofit is off."),
            counted_then,
            unreached_yes,
        )
    };
    assert_eq!(asked, Ok(Asked::Ok));
    assert_eq!(
        SEEN.lock().expect("unpoisoned").take(),
        Some(Seen {
            manager: game.object.as_ptr() as usize,
            title: b"#{ERRMSG_TITLE_WARNING}".to_vec(),
            message: b"Retrofit is off.".to_vec(),
            force_dynamic: false,
            breadcrumb_there: true,
        })
    );
    assert_eq!(THEN_CALLS.load(Ordering::Relaxed), 1, "OK calls back");
    assert_eq!(
        breadcrumb_text(&path),
        Some(format!("{BREADCRUMB_HEADER}\r\nRetrofit is off.")),
        "asking leaves it, with the words"
    );
    assert_eq!(
        unanswered(&path),
        Ok(Some(Unanswered {
            words: "Retrofit is off.".to_owned(),
            question: None
        })),
        "a start finds what got no answer"
    );
    popup.clear_breadcrumb();
    assert_eq!(unanswered(&path), Ok(None));
    assert!(!path.exists());
    popup.clear_breadcrumb();

    // Without a YES/NO popup, a message with a question is shown with OK and its plain text.
    let message = asking(
        c"Retrofit 0.9.0 is out.",
        c"Retrofit 0.9.0 is out. Open its page?",
    );
    // SAFETY: as above.
    let asked = unsafe { popup.ask(manager, ok, &message, counted_then, unreached_yes) };
    assert_eq!(asked, Ok(Asked::Ok));
    let seen = SEEN.lock().expect("unpoisoned").take().expect("asked");
    assert_eq!(seen.message, b"Retrofit 0.9.0 is out.");
    assert_eq!(THEN_CALLS.load(Ordering::Relaxed), 2);
    popup.clear_breadcrumb();
}

/// What the fake YES/NO popup received.
#[derive(Debug, PartialEq, Eq)]
struct SeenYesNo {
    title: Vec<u8>,
    message: Vec<u8>,
    breadcrumb_there: bool,
}

static YES_NO_SEEN: Mutex<Option<SeenYesNo>> = Mutex::new(None);
static YES_NO_BREADCRUMB: Mutex<Option<PathBuf>> = Mutex::new(None);
static YES_CALLS: AtomicU32 = AtomicU32::new(0);

fn counted_yes() {
    YES_CALLS.fetch_add(1, Ordering::Relaxed);
}

fn unreached_no() {
    panic!("the player pressed YES");
}

// Handles its arguments like the game's YES/NO popup, with the player pressing YES.
unsafe extern "C-unwind" fn fake_yes_no(
    _manager: *mut c_void,
    title: *const MsvcString,
    message: *const MsvcString,
    on_yes: *const PlainFunction,
    on_no: *const PlainFunction,
) {
    let breadcrumb_there = YES_NO_BREADCRUMB
        .lock()
        .expect("unpoisoned")
        .as_deref()
        .is_some_and(Path::is_file);
    // SAFETY: `ask_yes_no` passes two live strings and two live functions.
    unsafe {
        assert!(!on_no.is_null());
        press_ok(on_yes);
        *YES_NO_SEEN.lock().expect("unpoisoned") = Some(SeenYesNo {
            title: (*title).bytes().to_vec(),
            message: (*message).bytes().to_vec(),
            breadcrumb_there,
        });
    }
}

// Only this test uses the fake YES/NO popup and its statics.
#[test]
fn a_message_that_asks_goes_through_the_managers_yes_no_with_its_plain_words_in_the_breadcrumb() {
    let game = FakeGame::with_ok(unreached_ok).with_yes_no(fake_yes_no);
    let folder = TestFolder::new("popup-yes-no");
    let path = folder.join("popup.notice");
    *YES_NO_BREADCRUMB.lock().expect("unpoisoned") = Some(path.clone());
    let popup = popup(&game, path.clone());
    let manager = game.object.as_ptr();
    // SAFETY: the fake game's live cells and objects, on this thread.
    let ok = unsafe { popup.game.of(manager) }.expect("the game's OK popup");
    let message = asking(
        c"Retrofit 0.9.0 is out.",
        c"Retrofit 0.9.0 is out. Open its page?",
    );
    // SAFETY: as above.
    let asked = unsafe { popup.ask(manager, ok, &message, unreached_no, counted_yes) };
    assert_eq!(asked, Ok(Asked::YesNo));
    assert_eq!(
        YES_NO_SEEN.lock().expect("unpoisoned").take(),
        Some(SeenYesNo {
            title: b"#{ERRMSG_TITLE_WARNING}".to_vec(),
            message: b"Retrofit 0.9.0 is out. Open its page?".to_vec(),
            breadcrumb_there: true,
        })
    );
    assert_eq!(YES_CALLS.load(Ordering::Relaxed), 1, "YES calls back");
    assert_eq!(
        unanswered(&path),
        Ok(Some(Unanswered {
            words: "Retrofit 0.9.0 is out.".to_owned(),
            question: Some("Retrofit 0.9.0 is out. Open its page?".to_owned())
        })),
        "a start asks it again"
    );
    popup.clear_breadcrumb();

    // With another module's function in the slot, the YES/NO popup counts as missing.
    let hooked = Popup {
        game: GamePopup {
            yes_no_popup: popup.game.yes_no_popup.map(|found| found + 1),
            ..game.popup()
        },
        breadcrumb: path,
    };
    // SAFETY: as above.
    let yes_no = unsafe { hooked.game.yes_no_of(manager) };
    assert!(yes_no.is_none());
    assert_eq!(UNREACHED_CALLS.load(Ordering::Relaxed), 0);
}

#[test]
fn no_manager_yet_waits_and_no_breadcrumb_refuses_with_none_left() {
    let folder = TestFolder::new("popup-refused");
    let mut game = FakeGame::with_ok(unreached_ok);
    let object = *game.instance;
    *game.instance = 0;
    let early = popup(&game, folder.join("popup.notice"));
    // SAFETY: the fake game's live cells and objects, on this thread.
    assert_eq!(unsafe { early.game.manager() }, None);
    *game.instance = object;

    let nowhere = folder
        .join("gone")
        .join(retrofit_update::layout::NOTICE_FILE);
    let unwritable = popup(&game, nowhere.clone());
    // SAFETY: as above.
    let ok = unsafe { unwritable.game.of(game.object.as_ptr()) }.expect("the game's");
    // SAFETY: as above; `ask` fails before it calls anything.
    let refused = unsafe { unwritable.ask(game.object.as_ptr(), ok, &plain(c"m"), || {}, || {}) };
    assert!(
        refused
            .as_ref()
            .is_err_and(|why| why.contains("could not be written")),
        "{refused:?}"
    );
    assert!(!nowhere.exists());

    assert_eq!(UNREACHED_CALLS.load(Ordering::Relaxed), 0);
}

static OK_CALLS: AtomicU32 = AtomicU32::new(0);

/// The messages the game was asked to show, in order.
static ASKED: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
/// The hook's clock in milliseconds; each step advances it by the step's time.
static NOW_MILLIS: AtomicU64 = AtomicU64::new(0);

fn test_clock() -> u64 {
    NOW_MILLIS.load(Ordering::Relaxed)
}

// The game's OK popup, answered at once.
unsafe extern "C-unwind" fn counted_ok(
    _manager: *mut c_void,
    _title: *const MsvcString,
    message: *const MsvcString,
    _force_dynamic: bool,
    on_ok: *const PlainFunction,
) {
    OK_CALLS.fetch_add(1, Ordering::Relaxed);
    // SAFETY: `ask` passes live arguments.
    unsafe {
        ASKED
            .lock()
            .expect("unpoisoned")
            .push((*message).bytes().to_vec());
        press_ok(on_ok);
    }
}

/// Whether the player answers the next YES/NO popups with NO.
static ANSWER_NO: AtomicBool = AtomicBool::new(false);

// The game's YES/NO popup, answered at once: YES unless `ANSWER_NO` is set.
unsafe extern "C-unwind" fn counted_yes_no(
    _manager: *mut c_void,
    _title: *const MsvcString,
    message: *const MsvcString,
    on_yes: *const PlainFunction,
    on_no: *const PlainFunction,
) {
    OK_CALLS.fetch_add(1, Ordering::Relaxed);
    // SAFETY: `ask_yes_no` passes live arguments.
    unsafe {
        ASKED
            .lock()
            .expect("unpoisoned")
            .push((*message).bytes().to_vec());
        press_ok(if ANSWER_NO.load(Ordering::Relaxed) {
            on_no
        } else {
            on_yes
        });
    }
}

static PAGES_OPENED: AtomicU32 = AtomicU32::new(0);

fn test_open_page() -> String {
    PAGES_OPENED.fetch_add(1, Ordering::Relaxed);
    "page: opened in the test".to_owned()
}

fn asked() -> Vec<Vec<u8>> {
    ASKED.lock().expect("unpoisoned").clone()
}

// The only test that sets HOOK and drives `after_update`, so the module's statics are not shared.
#[test]
fn the_menu_shows_each_message_once_a_second_into_a_visit_one_at_a_time() {
    // Leaked: HOOK keeps the fake game's addresses and the outbox for the rest of the process.
    let game = Box::leak(Box::new(
        FakeGame::with_ok(counted_ok).with_yes_no(counted_yes_no),
    ));
    let outbox: &'static Outbox = Box::leak(Box::new(Outbox::new()));
    let object = *game.instance;
    let folder = TestFolder::new("popup-menu");
    let path = folder.join("popup.notice");
    let installed = HOOK.set(Hook {
        popup: popup(game, path.clone()),
        outbox,
        clock: test_clock,
        open_page: test_open_page,
        given_up: AtomicBool::new(false),
    });
    assert!(installed.is_ok(), "HOOK was free");
    let post = |popup: &CStr, shown: Option<Shown>| {
        outbox.post(Message {
            popup: popup.to_owned(),
            question: None,
            alert: None,
            shown,
        })
    };
    assert_eq!(
        post(c"too early", None),
        Err("the main menu cannot show it in this run")
    );
    // Opened as `install` does, with the start-up notice first.
    outbox.open(
        Screen::Menu,
        [Message {
            popup: c"the start's notice".to_owned(),
            question: None,
            alert: None,
            shown: None,
        }],
    );
    let shown_runs: &'static AtomicU32 = Box::leak(Box::new(AtomicU32::new(0)));
    let counted = || -> Option<Shown> {
        Some(Box::new(|| {
            shown_runs.fetch_add(1, Ordering::Relaxed);
        }))
    };
    let menu = std::ptr::null_mut();
    let step = |dt: f32| {
        NOW_MILLIS.fetch_add((dt * 1000.0) as u64, Ordering::Relaxed);
        // Called as the menu's update calls it, with the fake game's live cells and objects.
        after_update(menu, dt);
    };
    let steps = |count: usize| (0..count).for_each(|_| step(0.1));

    steps(9);
    assert_eq!(OK_CALLS.load(Ordering::Relaxed), 0, "before a second");
    // A second has passed, but the game has no manager yet.
    *game.instance = 0;
    steps(5);
    assert_eq!(OK_CALLS.load(Ordering::Relaxed), 0, "no manager yet");
    assert!(!UP.load(Ordering::Relaxed));
    assert!(!path.exists(), "nothing asked yet");

    *game.instance = object;
    step(0.1);
    assert_eq!(asked(), [b"the start's notice".to_vec()]);
    assert!(
        OK_PRESSED.load(Ordering::Relaxed),
        "the OK reached `ok_pressed`"
    );
    assert!(path.is_file(), "OK pressed in the same frame: kept");
    // Posted while the first popup is closing, so it waits.
    assert_eq!(post(c"downloaded in the menu", counted()), Ok(Waits::Menu));
    steps(4);
    assert!(
        path.is_file(),
        "kept while the game may still close the popup"
    );
    assert_eq!(OK_CALLS.load(Ordering::Relaxed), 1, "one popup at a time");
    step(0.1);
    assert!(!path.exists(), "gone once the menu ran on past the close");
    assert_eq!(
        OK_CALLS.load(Ordering::Relaxed),
        1,
        "not in the same update"
    );
    step(0.1);
    assert_eq!(
        asked().last().map(Vec::as_slice),
        Some(&b"downloaded in the menu"[..]),
        "the menu has been up for long: at once"
    );
    assert_eq!(
        shown_runs.load(Ordering::Relaxed),
        0,
        "OK pressed, not yet settled"
    );
    steps(4);
    assert_eq!(shown_runs.load(Ordering::Relaxed), 0);
    step(0.1);
    assert!(!path.exists());
    assert_eq!(
        shown_runs.load(Ordering::Relaxed),
        1,
        "shown once its OK has settled"
    );
    steps(25);
    assert_eq!(OK_CALLS.load(Ordering::Relaxed), 2, "nothing else waits");

    // While a world runs the menu does not update; messages wait until a second into the next visit, oldest first.
    assert_eq!(post(c"downloaded in a world", None), Ok(Waits::Menu));
    assert_eq!(post(c"posted after it", None), Ok(Waits::Menu));
    NOW_MILLIS.fetch_add(60_000, Ordering::Relaxed);
    steps(9);
    assert_eq!(
        OK_CALLS.load(Ordering::Relaxed),
        2,
        "a new visit waits its second"
    );
    // Ten steps of 0.1 add up to just over a second in f32.
    step(0.1);
    assert_eq!(
        asked().last().map(Vec::as_slice),
        Some(&b"downloaded in a world"[..])
    );
    steps(5);
    assert!(!path.exists());
    assert_eq!(OK_CALLS.load(Ordering::Relaxed), 3);
    step(0.1);
    assert_eq!(
        asked().last().map(Vec::as_slice),
        Some(&b"posted after it"[..])
    );
    steps(5);
    assert!(!path.exists());

    // A message that could not be shown is tried once, never counts as shown, and the queue moves on.
    fs::create_dir(&path).expect("a folder where the breadcrumb goes");
    assert_eq!(post(c"not shown", counted()), Ok(Waits::Menu));
    assert_eq!(post(c"shown after it", None), Ok(Waits::Menu));
    step(0.1);
    assert_eq!(OK_CALLS.load(Ordering::Relaxed), 4, "no breadcrumb, no ask");
    assert!(!UP.load(Ordering::Relaxed));
    fs::remove_dir(&path).expect("the folder removed");
    step(0.1);
    assert_eq!(
        asked().last().map(Vec::as_slice),
        Some(&b"shown after it"[..])
    );
    steps(5);
    assert!(!path.exists());
    assert_eq!(OK_CALLS.load(Ordering::Relaxed), 5);
    assert_eq!(
        shown_runs.load(Ordering::Relaxed),
        1,
        "the one not shown never ran"
    );

    // A message with a question: YES opens the page only after the popup has closed.
    assert_eq!(
        outbox.post(asking(c"out", c"out, open its page?")),
        Ok(Waits::Menu)
    );
    step(0.1);
    assert_eq!(
        asked().last().map(Vec::as_slice),
        Some(&b"out, open its page?"[..])
    );
    assert_eq!(
        PAGES_OPENED.load(Ordering::Relaxed),
        0,
        "the popup closes first"
    );
    let ((), lines) = log::capture::lines(|| steps(5));
    assert_eq!(PAGES_OPENED.load(Ordering::Relaxed), 1);
    assert_eq!(lines, ["page: opened in the test"]);
    assert!(!path.exists());
    assert_eq!(OK_CALLS.load(Ordering::Relaxed), 6);

    // NO is an answer too: the message counts as shown and the breadcrumb goes, but no page opens.
    ANSWER_NO.store(true, Ordering::Relaxed);
    assert_eq!(
        outbox.post(Message {
            shown: counted(),
            ..asking(c"out again", c"out again, open its page?")
        }),
        Ok(Waits::Menu)
    );
    step(0.1);
    assert_eq!(
        asked().last().map(Vec::as_slice),
        Some(&b"out again, open its page?"[..])
    );
    assert!(path.is_file());
    steps(5);
    assert!(!path.exists());
    assert_eq!(PAGES_OPENED.load(Ordering::Relaxed), 1, "NO opens nothing");
    assert_eq!(shown_runs.load(Ordering::Relaxed), 2, "NO is an answer");
    assert_eq!(OK_CALLS.load(Ordering::Relaxed), 7);

    // A manager of another class: no popups for the rest of the run, and nothing is taken from the queue, so a message
    // with an alert line stays for a world.
    outbox.open(Screen::World, None);
    let with_line = Message {
        popup: c"for either".to_owned(),
        question: None,
        alert: Some(c"a line".to_owned()),
        shown: None,
    };
    assert_eq!(outbox.post(with_line), Ok(Waits::Either));
    let real = game.object[0];
    game.object[0] = real + 8;
    let ((), lines) = log::capture::lines(|| step(0.1));
    assert!(
        matches!(&lines[..], [line] if line.starts_with("menu notice: none in this run, ")
            && line.ends_with("not its class's; a world's alert line shows what has one")),
        "{lines:?}"
    );
    game.object[0] = real;
    let ((), lines) = log::capture::lines(|| steps(20));
    assert!(lines.is_empty(), "said once: {lines:?}");
    assert_eq!(OK_CALLS.load(Ordering::Relaxed), 7, "given up for this run");
    assert!(!path.exists());
    assert_eq!(
        post(c"menu only", None),
        Err("the main menu cannot show it in this run")
    );
    assert_eq!(
        outbox.take(Screen::World).map(|left| left.popup),
        Some(c"for either".to_owned())
    );
}
