use std::ffi::CString;
use std::sync::Mutex;
use std::sync::atomic::AtomicU32;

use super::*;
use crate::hooks::outbox::{Message, Shown, Waits};

/// What the fake alert saw.
#[derive(Debug, PartialEq)]
struct Seen {
    manager: usize,
    text: Vec<u8>,
    seconds: f32,
    via_callback: bool,
}

/// A stand-in InGameGuiManager and its HudGui2: a 36-slot manager vtable with the alert in slot 17, a HUD vtable, a
/// manager whose shared pointer at +0x20 holds the HUD, a HUD with its alert seconds at +0x19c, and the instance cell.
struct FakeGame {
    manager_vtable: Box<[usize; 36]>,
    hud_vtable: Box<[usize; 78]>,
    manager: Box<[usize; 8]>,
    hud: Box<[u64; 0x230 / 8]>,
    instance: Box<usize>,
}

impl FakeGame {
    fn with_alert(alert: AlertFn) -> Self {
        let mut manager_vtable = Box::new([0usize; 36]);
        manager_vtable[ALERT_TEXT_SLOT as usize] = alert as usize;
        let hud_vtable = Box::new([0usize; 78]);
        let mut hud = Box::new([0u64; 0x230 / 8]);
        hud[0] = hud_vtable.as_ptr() as u64;
        let mut manager = Box::new([0usize; 8]);
        manager[0] = manager_vtable.as_ptr() as usize;
        manager[MANAGER_HUD_OFFSET / 8] = hud.as_ptr() as usize;
        let instance = Box::new(manager.as_ptr() as usize);
        Self {
            manager_vtable,
            hud_vtable,
            manager,
            hud,
            instance,
        }
    }

    fn alert(&self) -> Alert {
        Alert {
            instance: &raw const *self.instance as usize,
            manager_vtable: self.manager_vtable.as_ptr() as usize,
            alert_text: self.manager_vtable[ALERT_TEXT_SLOT as usize],
            hud_vtable: self.hud_vtable.as_ptr() as usize,
        }
    }

    fn seconds_cell(&mut self) -> *mut f32 {
        // SAFETY: inside the HUD's 0x230 bytes.
        unsafe {
            self.hud
                .as_mut_ptr()
                .byte_add(HUD_ALERT_SECONDS_OFFSET)
                .cast()
        }
    }

    fn set_seconds(&mut self, seconds: f32) {
        // SAFETY: the HUD's own f32.
        unsafe { self.seconds_cell().write(seconds) }
    }

    fn seconds(&mut self) -> f32 {
        // SAFETY: as above.
        unsafe { self.seconds_cell().read() }
    }
}

static UNREACHED_CALLS: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn unreached_alert(
    _manager: *mut c_void,
    _text: *const MsvcString,
    _seconds: f32,
    _via_callback: bool,
) {
    UNREACHED_CALLS.fetch_add(1, Ordering::Relaxed);
}

#[test]
fn no_manager_or_no_hud_is_not_ready_and_another_class_or_a_hooked_slot_is_foreign() {
    let mut game = FakeGame::with_alert(unreached_alert);
    let target = |alert: &Alert| {
        // SAFETY: the fake game's live cells and objects, on this thread.
        unsafe { alert.target() }.map(|target| (target.manager as usize, target.hud as usize))
    };
    let manager = game.manager.as_ptr() as usize;
    let hud = game.hud.as_ptr() as usize;
    assert_eq!(target(&game.alert()), Ok((manager, hud)));

    *game.instance = 0;
    assert_eq!(target(&game.alert()), Err(NotNow::NotReady));
    *game.instance = manager;
    game.manager[MANAGER_HUD_OFFSET / 8] = 0;
    assert_eq!(target(&game.alert()), Err(NotNow::NotReady));
    game.manager[MANAGER_HUD_OFFSET / 8] = hud;

    let foreign = |alert: Alert, said: &str| {
        let found = target(&alert);
        assert!(
            matches!(&found, Err(NotNow::Foreign(why)) if why.contains(said)),
            "{found:?}"
        );
    };
    let mut other = game.alert();
    other.manager_vtable += 8;
    foreign(other, "not its class's");
    let mut hooked = game.alert();
    hooked.alert_text += 1;
    foreign(hooked, "another module hooked it");
    let mut other_hud = game.alert();
    other_hud.hud_vtable += 8;
    foreign(other_hud, "not HudGui2's");
    assert_eq!(UNREACHED_CALLS.load(Ordering::Relaxed), 0);
}

static ORIGINAL_CALLS: AtomicU32 = AtomicU32::new(0);
/// How many times the game's update had run when the alert was last called.
static ORIGINAL_CALLS_AT_ALERT: AtomicU32 = AtomicU32::new(0);
static START_CALLS: AtomicU32 = AtomicU32::new(0);
static LIFTED_CALLS: AtomicU32 = AtomicU32::new(0);
static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C-unwind" fn counted_update(_state: *mut c_void, _dt: f32) {
    ORIGINAL_CALLS.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "C-unwind" fn counted_start(_state: *mut c_void) {
    START_CALLS.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "C-unwind" fn counted_lifted(_state: *mut c_void) {
    LIFTED_CALLS.fetch_add(1, Ordering::Relaxed);
}

// Treats its arguments as the game's alert does: copies the text and puts the seconds in the HUD's timer.
unsafe extern "C" fn counted_alert(
    manager: *mut c_void,
    text: *const MsvcString,
    seconds: f32,
    via_callback: bool,
) {
    ORIGINAL_CALLS_AT_ALERT.store(ORIGINAL_CALLS.load(Ordering::Relaxed), Ordering::Relaxed);
    // SAFETY: what `set` passes: the live manager whose HUD is at +0x20, and a live string.
    unsafe {
        let hud = manager
            .byte_add(MANAGER_HUD_OFFSET)
            .cast::<*mut u8>()
            .read();
        hud.add(HUD_ALERT_SECONDS_OFFSET)
            .cast::<f32>()
            .write(seconds);
        SEEN.lock().expect("unpoisoned").push(Seen {
            manager: manager as usize,
            text: (*text).bytes().to_vec(),
            seconds,
            via_callback,
        });
    }
}

fn seen() -> usize {
    SEEN.lock().expect("unpoisoned").len()
}

fn message(popup: &str, alert: Option<&str>, shown: Option<Shown>) -> Message {
    Message {
        popup: CString::new(popup).expect("no NUL"),
        question: None,
        alert: alert.map(|alert| CString::new(alert).expect("no NUL")),
        shown,
    }
}

// The only test that sets HOOK and drives the detours, so the statics behind them have a single user.
#[test]
fn a_world_sets_each_line_once_three_seconds_after_its_loading_screen_lifted_while_no_other_alert_shows()
 {
    // Leaked: HOOK keeps its addresses and its outbox for the rest of the process.
    let game = Box::leak(Box::new(FakeGame::with_alert(counted_alert)));
    let outbox: &'static Outbox = Box::leak(Box::new(Outbox::new()));
    let manager = *game.instance;
    let installed = HOOK.set(Hook {
        update: counted_update,
        start: counted_start,
        lifted: counted_lifted,
        alert: game.alert(),
        outbox,
        save_path_pinned: false,
        given_up: AtomicBool::new(false),
    });
    assert!(installed.is_ok(), "HOOK was free");
    outbox.open(Screen::Menu, None);
    outbox.open(Screen::World, None);
    let shown_runs: &'static AtomicU32 = Box::leak(Box::new(AtomicU32::new(0)));
    let counted: Shown = Box::new(|| {
        shown_runs.fetch_add(1, Ordering::Relaxed);
    });
    assert_eq!(
        outbox.post(message("needs a setup", None, None)),
        Ok(Waits::Menu)
    );
    assert_eq!(
        outbox.post(message(
            "downloaded",
            Some("Retrofit 0.4.2 downloaded."),
            Some(counted)
        )),
        Ok(Waits::Either)
    );
    let state = std::ptr::null_mut();
    // A sixteenth of a second: exact in f32, so three seconds are 48 steps to the bit.
    const STEP: f32 = 0.0625;
    let step = |dt: f32| {
        // SAFETY: as the main loop calls it, with the fake game's live cells and objects.
        unsafe { update(state, dt) }
    };
    let steps = |count: usize| (0..count).for_each(|_| step(STEP));
    // SAFETY: as the state switch calls it.
    let begin_world = || unsafe { start(state) };
    // SAFETY: as the main loop calls it.
    let lift_screen = || unsafe { lifted(state) };

    steps(240);
    assert_eq!(seen(), 0, "no world has lifted its screen");
    // A world loads behind its loading screen, however long that takes.
    begin_world();
    steps(240);
    assert_eq!(seen(), 0, "the loading screen is up");
    // Three seconds after the lift but no manager yet: the line waits for one.
    lift_screen();
    *game.instance = 0;
    steps(60);
    assert_eq!(seen(), 0, "no manager");
    *game.instance = manager;
    // Another alert shows: the line waits for it to fade out.
    game.set_seconds(0.5);
    steps(3);
    assert_eq!(seen(), 0, "another alert shows");
    game.set_seconds(0.0);
    step(STEP);
    assert_eq!(
        SEEN.lock().expect("unpoisoned").last(),
        Some(&Seen {
            manager,
            text: b"Retrofit 0.4.2 downloaded.".to_vec(),
            // Twice the game's own 4 s.
            seconds: 8.0,
            via_callback: false,
        })
    );
    assert_eq!(game.seconds(), 8.0, "the line shows");
    assert_eq!(
        ORIGINAL_CALLS_AT_ALERT.load(Ordering::Relaxed),
        ORIGINAL_CALLS.load(Ordering::Relaxed),
        "the game's update ran first"
    );
    assert_eq!(shown_runs.load(Ordering::Relaxed), 1, "shown once set");
    assert_eq!(
        outbox.take(Screen::Menu).map(|left| left.popup),
        Some(c"needs a setup".to_owned()),
        "a message with no line stays for the menu"
    );

    // A second line waits for the first to fade out, then for the next world's own lift plus three seconds.
    outbox
        .post(message("again", Some("second line"), None))
        .expect("open");
    steps(20);
    assert_eq!(seen(), 1, "the first line still shows");
    begin_world();
    game.set_seconds(0.0);
    steps(240);
    assert_eq!(seen(), 1, "the next world loads behind its screen");
    lift_screen();
    steps(47);
    assert_eq!(seen(), 1, "three seconds from its own lift");
    step(STEP);
    assert_eq!(
        SEEN.lock()
            .expect("unpoisoned")
            .last()
            .map(|seen| seen.text.clone()),
        Some(b"second line".to_vec())
    );
    game.set_seconds(0.0);
    steps(20);
    assert_eq!(seen(), 2, "nothing else waits");

    // A manager of another class: no more lines in this run, and whatever waits goes to the menu.
    outbox
        .post(message("for the menu", Some("third line"), None))
        .expect("open");
    let real = game.manager[0];
    game.manager[0] = real + 8;
    let ((), lines) = log::capture::lines(|| step(STEP));
    assert!(
        matches!(&lines[..], [line] if line.starts_with("world notice: none in this run, ")
            && line.ends_with("not its class's; the main menu shows what waits")),
        "{lines:?}"
    );
    game.manager[0] = real;
    let ((), lines) = log::capture::lines(|| steps(240));
    assert!(lines.is_empty(), "said once: {lines:?}");
    assert_eq!(seen(), 2, "given up for this run");
    assert_eq!(
        outbox.post(message("menu now", Some("line"), None)),
        Ok(Waits::Menu)
    );
    assert_eq!(
        outbox.take(Screen::Menu).map(|left| left.popup),
        Some(c"for the menu".to_owned())
    );
    assert_eq!(ORIGINAL_CALLS.load(Ordering::Relaxed), 1113);
    assert_eq!(
        (
            START_CALLS.load(Ordering::Relaxed),
            LIFTED_CALLS.load(Ordering::Relaxed)
        ),
        (2, 2),
        "the game's start and lifted handler ran each time"
    );
}

/// Runs `save_path` on a fake GameState whose start info holds `path` at `SAVE_PATH`.
fn save_path_of(path: &CStr) -> Option<PathBuf> {
    let mut info = [0u8; SAVE_PATH + size_of::<MsvcString>()];
    // SAFETY: the string's room in the fake start info, unaligned as a byte array is.
    unsafe {
        info.as_mut_ptr()
            .add(SAVE_PATH)
            .cast::<MsvcString>()
            .write_unaligned(MsvcString::over(path));
    };
    let mut state = [0usize; 2];
    state[START_INFO / size_of::<usize>()] = info.as_ptr() as usize;
    // SAFETY: a fake GameState whose start info lives for the call.
    unsafe { save_path(state.as_mut_ptr().cast()) }
}

#[test]
fn the_save_path_is_read_from_the_start_info_short_or_long() {
    assert_eq!(save_path_of(c"C:\\a.db"), Some(PathBuf::from("C:\\a.db")));
    let long =
        c"C:\\Users\\Player\\AppData\\Roaming\\Axolot Games\\Scrap Mechanic\\User\\Save\\world.db";
    assert_eq!(
        save_path_of(long),
        Some(PathBuf::from(long.to_str().expect("ASCII")))
    );
    assert_eq!(save_path_of(c""), None);
    let mut state = [0usize; 2];
    // SAFETY: a fake GameState with no start info.
    assert_eq!(unsafe { save_path(state.as_mut_ptr().cast()) }, None);
}
