//! Shows Retrofit's messages (`hooks::outbox`) in the main menu with the game's own popups: the start-up notice and
//! whatever the updater finds while the game runs. A message that offers Retrofit's page uses the game's YES/NO popup
//! instead of the OK one, and its YES opens the page (`crate::page`) after the popup has closed.
//!
//! `after_update` runs after the main menu's update (`hooks::main_menu`). Once the menu has been up for about a second
//! in the current visit, it queues the oldest waiting message with PopUpManager just as the game queues its own Welcome
//! popup, on the main thread and through the manager's single instance, so it gets the game's look and sounds. One of
//! our popups is up at a time. The menu does not update while a world is loaded, so a message posted then waits for
//! the next visit to the menu unless the world shows it first.
//!
//! Before the game is asked, a breadcrumb file ([`retrofit_update::layout::NOTICE_FILE`]) records the popup's text and
//! question; it is deleted shortly after the answer. If the game crashed or closed first, the next start finds the
//! file and shows that notice again (`unanswered`), so only an answer removes it.

use std::ffi::{CStr, CString, c_void};
use std::fs;
use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use retrofit_update::disk;

use crate::game::build::PopupSites;
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::game_popup::{self, GamePopup, OkFn};
use crate::hooks::main_menu;
use crate::hooks::outbox::{Message, Outbox, Screen};
use crate::hooks::visit::{Visit, since_start, waited_after};
use crate::module::Pinned;
use crate::{log, page};

/// First line of the breadcrumb, for a player who opens it; the popup's text and question follow.
const BREADCRUMB_HEADER: &str = "Retrofit asked the game for the main menu notice below and waits for its answer, \
    which deletes this file; until then this version shows that notice again at every start.";
/// Separates the popup's text from its question in the breadcrumb. No popup text contains a NUL.
const QUESTION_AFTER: char = '\0';
/// Read limit for the breadcrumb; a popup's text is far shorter.
const MOST_BREADCRUMB_BYTES: u64 = 4096;
/// How long the menu has to be up in a visit before a popup is queued. The game queues its own Welcome popup at
/// 0.75 s, so on a first start the game's popup comes first and ours after it.
const DELAY_SECONDS: f32 = 1.0;
/// Menu time after the answer before the breadcrumb is deleted; the game has closed the popup by then, fade included.
const SETTLE_SECONDS: f32 = 0.5;

static HOOK: OnceLock<Hook> = OnceLock::new();
/// The menu's current visit; only the main thread steps it.
static VISIT: Visit = Visit::new();
/// Set from the moment a popup is asked for until the menu has run on past its answer.
static UP: AtomicBool = AtomicBool::new(false);
/// Set by the popup's OK, YES or NO.
static OK_PRESSED: AtomicBool = AtomicBool::new(false);
/// Set by YES on a popup that offers Retrofit's page.
static YES_PRESSED: AtomicBool = AtomicBool::new(false);
/// Menu time since the answer in seconds, as `f32` bits; only the main thread writes it.
static SINCE_OK: AtomicU32 = AtomicU32::new(0);
/// Text of the popup that is up.
static WORDS: Mutex<Option<CString>> = Mutex::new(None);

struct Hook {
    popup: Popup,
    outbox: &'static Outbox,
    /// Milliseconds on a monotonic clock.
    clock: fn() -> u64,
    /// Opens Retrofit's page and returns a log line saying where.
    open_page: fn() -> String,
    /// Set once the manager differs from what discovery found; no more popups are asked for in this run.
    given_up: AtomicBool,
}

/// The game's popup, and the path of the breadcrumb written before it is shown.
struct Popup {
    game: GamePopup,
    breadcrumb: PathBuf,
}

/// Hooks the main menu's update (`main_menu::install`; `pinned` keeps this module loaded for good) and opens `outbox`
/// to the menu with `first` at the head of the queue. The breadcrumb is written at `breadcrumb`.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`.
pub unsafe fn install(
    pinned: &Pinned,
    image: &Image,
    sites: &PopupSites,
    outbox: &'static Outbox,
    first: Vec<Message>,
    breadcrumb: PathBuf,
) -> Result<(), InstallError> {
    let popup = Popup {
        game: GamePopup::at(image, sites)?,
        breadcrumb,
    };
    HOOK.set(Hook {
        popup,
        outbox,
        clock: since_start,
        open_page: page::open,
        given_up: AtomicBool::new(false),
    })
    .map_err(|_| InstallError::AlreadyInstalled)?;
    // SAFETY: the caller's contract. HOOK is set first, so the menu's update always finds it.
    unsafe {
        main_menu::install(
            pinned,
            image,
            sites.menu_update_slot_rva,
            &sites.menu_update,
        )
    }?;
    if sites.yes_no_popup.is_none() {
        log::line(
            "menu notice: the game's YES/NO popup was not found, so a notice that offers Retrofit's page shows with OK \
             alone",
        );
    } else if HOOK
        .get()
        .is_some_and(|hook| hook.popup.game.yes_no_popup.is_none())
    {
        log::line(
            "menu notice: the game's YES/NO popup lies outside the exe, so a notice that offers Retrofit's page shows \
             with OK alone",
        );
    }
    outbox.open(Screen::Menu, first);
    Ok(())
}

/// Returns the breadcrumb's contents for a popup with `words` and, if it asks, `question`.
pub fn breadcrumb_of(words: &CStr, question: Option<&CStr>) -> Vec<u8> {
    let mut text = format!("{BREADCRUMB_HEADER}\r\n").into_bytes();
    text.extend_from_slice(words.to_bytes());
    if let Some(question) = question {
        text.push(QUESTION_AFTER as u8);
        text.extend_from_slice(question.to_bytes());
    }
    text
}

/// A popup that never got its answer because the game crashed or closed while it was up or being asked for.
#[derive(Debug, PartialEq, Eq)]
pub struct Unanswered {
    pub words: String,
    /// The question asked with the YES/NO popup; `None` for an OK popup.
    pub question: Option<String>,
}

/// Reads the popup recorded at `breadcrumb`, or `None` when there is no breadcrumb.
pub fn unanswered(breadcrumb: &Path) -> Result<Option<Unanswered>, String> {
    let bytes = match disk::read_at_most(breadcrumb, MOST_BREADCRUMB_BYTES) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "{} could not be read ({error})",
                breadcrumb.display()
            ));
        }
    };
    let words = (bytes.len() as u64 <= MOST_BREADCRUMB_BYTES)
        .then(|| std::str::from_utf8(&bytes).ok())
        .flatten()
        .and_then(|text| text.strip_prefix(BREADCRUMB_HEADER)?.strip_prefix("\r\n"))
        .map(|text| match text.split_once(QUESTION_AFTER) {
            Some((words, question)) => (words, Some(question).filter(|asked| !asked.is_empty())),
            None => (text, None),
        })
        .filter(|(words, _)| !words.is_empty());
    match words {
        Some((words, question)) => Ok(Some(Unanswered {
            words: words.to_owned(),
            question: question.map(str::to_owned),
        })),
        None => Err(format!(
            "{} holds no notice's words (a version before 0.5.4 left it, or it was changed); the next popup's answer \
             deletes it",
            breadcrumb.display()
        )),
    }
}

// Only whole values are ever stored, so a poisoned lock still holds valid text.
fn words_up() -> MutexGuard<'static, Option<CString>> {
    WORDS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs after each main menu update, on the main thread. A panic in here is caught and costs only the popups.
pub fn after_update(_menu: *mut c_void, dt: f32) {
    let Some(hook) = HOOK.get() else {
        return;
    };
    let _ = panic::catch_unwind(AssertUnwindSafe(|| hook.after_update(dt)));
}

impl Hook {
    fn after_update(&self, dt: f32) {
        if self.given_up.load(Ordering::Relaxed) {
            return;
        }
        let visit = VISIT.step((self.clock)(), dt);
        if UP.load(Ordering::Relaxed) {
            self.settle(dt);
            return;
        }
        if visit < DELAY_SECONDS {
            return;
        }
        // SAFETY: on the main thread, from the menu's update, with the addresses discovery found.
        let Some(manager) = (unsafe { self.popup.game.manager() }) else {
            return;
        };
        // Checked before a message is taken, so a message the menu cannot show stays queued for a world.
        // SAFETY: as above; the manager lives as long as the game runs (created once, freed at exit).
        let ok = match unsafe { self.popup.game.of(manager) } {
            Ok(ok) => ok,
            Err(why) => {
                self.give_up(&why);
                return;
            }
        };
        let Some(message) = self.outbox.take(Screen::Menu) else {
            return;
        };
        let asks = message.question.is_some();
        // Set before anything that can panic, so each message is tried only once: after a panic UP stays set and
        // holds the rest back instead of retrying.
        UP.store(true, Ordering::Relaxed);
        // SAFETY: as above.
        let asked = unsafe {
            self.popup
                .ask(manager, ok, &message, ok_pressed, yes_pressed)
        };
        log::line(&match &asked {
            Ok(Asked::Ok) if asks => {
                "menu notice: queued at the main menu with OK alone, the game's YES/NO popup is not there (another \
                 module hooked its slot, or it was not found)"
                    .to_owned()
            }
            Ok(Asked::Ok) => "menu notice: queued at the main menu".to_owned(),
            Ok(Asked::YesNo) => {
                "menu notice: queued at the main menu, asking whether to open Retrofit's page"
                    .to_owned()
            }
            Err(why) => format!("menu notice: none, {why}"),
        });
        match asked {
            Ok(_) => *words_up() = Some(message.popup),
            Err(_) => UP.store(false, Ordering::Relaxed),
        }
    }

    // The manager is not the one discovery found: stop for this run and leave waiting messages to a world.
    fn give_up(&self, why: &str) {
        self.given_up.store(true, Ordering::Relaxed);
        self.outbox.close(Screen::Menu);
        let rest = if self.outbox.is_open(Screen::World) {
            "; a world's alert line shows what has one"
        } else {
            ""
        };
        log::line(&format!("menu notice: none in this run, {why}{rest}"));
    }

    // The breadcrumb goes and the message counts as shown only once the game is done closing the popup. YES opens the
    // page last, so a panic there costs only the page.
    fn settle(&self, dt: f32) {
        if !OK_PRESSED.load(Ordering::Relaxed) {
            return;
        }
        let since = waited_after(f32::from_bits(SINCE_OK.load(Ordering::Relaxed)), dt);
        if since < SETTLE_SECONDS {
            SINCE_OK.store(since.to_bits(), Ordering::Relaxed);
            return;
        }
        self.popup.clear_breadcrumb();
        SINCE_OK.store(0, Ordering::Relaxed);
        OK_PRESSED.store(false, Ordering::Relaxed);
        let yes = YES_PRESSED.swap(false, Ordering::Relaxed);
        UP.store(false, Ordering::Relaxed);
        let shown = words_up().take();
        if let Some(shown) = shown {
            self.outbox.shown(&shown);
        }
        if yes {
            log::line(&(self.open_page)());
        }
    }
}

/// OK on the OK popup (also Enter or Esc), or NO on the YES/NO popup: either way the notice was seen.
fn ok_pressed() {
    OK_PRESSED.store(true, Ordering::Relaxed);
}

/// YES on the YES/NO popup: the notice was seen and the player wants Retrofit's page.
fn yes_pressed() {
    YES_PRESSED.store(true, Ordering::Relaxed);
    OK_PRESSED.store(true, Ordering::Relaxed);
}

/// Which popup a message was shown with.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    Ok,
    YesNo,
}

impl Popup {
    /// Shows `message` through `manager`. A message with a question goes to the game's YES/NO popup, if the game has
    /// one, whose YES calls `on_yes` and NO calls `on_ok`. Otherwise its text goes to the OK popup `ok`, whose OK
    /// calls `on_ok`. The breadcrumb is written first, and nothing is shown if that fails.
    ///
    /// # Safety
    /// `ok` is what `GamePopup::of` returned for `manager`, which is a live object. Call on the main thread.
    unsafe fn ask(
        &self,
        manager: *const usize,
        ok: OkFn,
        message: &Message,
        on_ok: fn(),
        on_yes: fn(),
    ) -> Result<Asked, String> {
        let breadcrumb = breadcrumb_of(&message.popup, message.question.as_deref());
        if let Err(error) = fs::write(&self.breadcrumb, breadcrumb) {
            // A created but partly written file would be read at the next start as an unanswered notice.
            self.clear_breadcrumb();
            return Err(format!(
                "its breadcrumb {} could not be written ({error})",
                self.breadcrumb.display()
            ));
        }
        // SAFETY: the caller's contract.
        let yes_no = unsafe { self.game.yes_no_of(manager) };
        match message.question.as_deref().zip(yes_no) {
            Some((question, yes_no)) => {
                // SAFETY: the caller's contract; `yes_no` is what `yes_no_of` returned for `manager`.
                unsafe { game_popup::ask_yes_no(manager, yes_no, question, on_yes, on_ok) };
                Ok(Asked::YesNo)
            }
            None => {
                // SAFETY: the caller's contract.
                unsafe { game_popup::ask(manager, ok, &message.popup, on_ok) };
                Ok(Asked::Ok)
            }
        }
    }

    /// Deletes the breadcrumb. A file that is already gone is fine; any other failure is logged with its consequence.
    fn clear_breadcrumb(&self) {
        match fs::remove_file(&self.breadcrumb) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => log::line(&format!(
                "menu notice: {} could not be deleted ({error}), so the next start shows its notice again",
                self.breadcrumb.display()
            )),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
