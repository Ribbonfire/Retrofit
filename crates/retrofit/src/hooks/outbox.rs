//! Messages for the player, held until a game screen that can show them is up. The main menu shows any message as the
//! game's OK or YES/NO popup (`hooks::popup`); a world shows only those with a short line for the HUD alert
//! (`hooks::alert`). Any thread may post, and each screen's update takes the oldest message it can show on the main
//! thread. A message is shown once, by whichever screen takes it first, and the same text is queued at most once per
//! run.

use std::collections::VecDeque;
use std::ffi::{CStr, CString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};

/// Runs once the player has seen a message: on the main thread, or on the posting thread if the same text was already
/// shown.
pub type Shown = Box<dyn FnOnce() + Send>;

pub struct Message {
    /// The text of the main menu popup.
    pub popup: CString,
    /// For a message that offers Retrofit's page: the question for the game's YES/NO popup, where YES opens the page.
    /// The menu falls back to `popup` with OK when the game has no YES/NO popup.
    pub question: Option<CString>,
    /// The line for a world's HUD alert, if the message has one.
    pub alert: Option<CString>,
    /// Runs after the popup's OK has been handled or the alert line has been set (`Outbox::shown`), and never for a
    /// message that was not shown. The outbox keeps it, so a taken message always has `None` here.
    pub shown: Option<Shown>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Menu,
    World,
}

/// Which screen a posted message waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waits {
    Menu,
    World,
    /// The main menu or a world, whichever is up first.
    Either,
}

pub struct Outbox {
    /// A poisoned lock still guards a consistent queue, since every change is a single call.
    line: Mutex<Line>,
    menu: AtomicBool,
    world: AtomicBool,
}

struct Line {
    /// The messages, oldest first.
    waiting: VecDeque<Message>,
    /// Every message queued in this run, whether still waiting or taken.
    known: Vec<Known>,
}

struct Known {
    popup: CString,
    was_shown: bool,
    then: Option<Shown>,
}

impl Line {
    // Records `message` and returns true if its text was not queued before.
    fn learn(&mut self, message: &mut Message) -> bool {
        if self.known(&message.popup).is_some() {
            return false;
        }
        self.known.push(Known {
            popup: message.popup.clone(),
            was_shown: false,
            then: message.shown.take(),
        });
        true
    }

    fn known(&mut self, popup: &CStr) -> Option<&mut Known> {
        (self.known.iter_mut()).find(|known| known.popup.as_c_str() == popup)
    }
}

/// The outbox shared by all hooks.
pub static OUTBOX: Outbox = Outbox::new();

impl Outbox {
    pub const fn new() -> Self {
        Self {
            line: Mutex::new(Line {
                waiting: VecDeque::new(),
                known: Vec::new(),
            }),
            menu: AtomicBool::new(false),
            world: AtomicBool::new(false),
        }
    }

    /// Opens `screen` for messages and puts `first`, in order, at the head of the queue. Text already queued in this
    /// run is skipped.
    pub fn open(&self, screen: Screen, first: impl IntoIterator<Item = Message>) {
        let mut line = self.lock();
        let mut at = 0;
        for mut message in first {
            if line.learn(&mut message) {
                line.waiting.insert(at, message);
                at += 1;
            }
        }
        drop(line);
        self.flag(screen).store(true, Ordering::Release);
    }

    /// Closes `screen` for good; its messages wait for the other screen.
    pub fn close(&self, screen: Screen) {
        self.flag(screen).store(false, Ordering::Release);
    }

    pub fn is_open(&self, screen: Screen) -> bool {
        self.flag(screen).load(Ordering::Acquire)
    }

    /// Queues `message` from any thread. Refused when no open screen can show it, or when its text was already queued
    /// in this run. In that case `message.shown` is not lost: if the earlier message has no callback (a notice left
    /// unanswered and asked again), it takes this one, and if the earlier message was already shown, it runs at once.
    pub fn post(&self, mut message: Message) -> Result<Waits, &'static str> {
        let menu = self.is_open(Screen::Menu);
        let world = message.alert.is_some() && self.is_open(Screen::World);
        let waits = match (menu, world) {
            (true, true) => Waits::Either,
            (true, false) => Waits::Menu,
            (false, true) => Waits::World,
            (false, false) if message.alert.is_some() => {
                return Err(
                    "neither the main menu nor a world's alert line can show it in this run",
                );
            }
            (false, false) => return Err("the main menu cannot show it in this run"),
        };
        let mut line = self.lock();
        if let Some(known) = line.known(&message.popup) {
            let due = if known.was_shown {
                message.shown
            } else {
                known.then = known.then.take().or(message.shown);
                None
            };
            drop(line);
            if let Some(then) = due {
                then();
            }
            return Err("the same words were shown or wait already in this run");
        }
        line.learn(&mut message);
        line.waiting.push_back(message);
        Ok(waits)
    }

    /// Replaces the text of the waiting message `said` with `now` and its question with `question`. Does nothing if no
    /// such message is waiting.
    pub fn reword(&self, said: &CStr, now: CString, question: Option<CString>) {
        let mut line = self.lock();
        let Some(at) = (line.waiting.iter()).position(|message| message.popup.as_c_str() == said)
        else {
            return;
        };
        if let Some(known) = line.known(said) {
            known.popup.clone_from(&now);
        }
        line.waiting[at].popup = now;
        line.waiting[at].question = question;
    }

    /// Takes the oldest message `screen` can show. Returns `None` if another thread holds the lock, so the main thread
    /// never blocks.
    pub fn take(&self, screen: Screen) -> Option<Message> {
        let mut line = match self.line.try_lock() {
            Ok(line) => line,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        let at = match screen {
            Screen::Menu => 0,
            Screen::World => line
                .waiting
                .iter()
                .position(|message| message.alert.is_some())?,
        };
        line.waiting.remove(at)
    }

    /// Marks the message with text `popup` as shown and runs its callback.
    pub fn shown(&self, popup: &CStr) {
        let then = self.lock().known(popup).and_then(|known| {
            known.was_shown = true;
            known.then.take()
        });
        if let Some(then) = then {
            then();
        }
    }

    fn flag(&self, screen: Screen) -> &AtomicBool {
        match screen {
            Screen::Menu => &self.menu,
            Screen::World => &self.world,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Line> {
        self.line.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicU32;

    use super::*;

    fn message(popup: &str, alert: Option<&str>) -> Message {
        Message {
            popup: CString::new(popup).expect("no NUL"),
            question: None,
            alert: alert.map(|alert| CString::new(alert).expect("no NUL")),
            shown: None,
        }
    }

    fn popup_of(message: Option<Message>) -> Option<String> {
        message.map(|message| message.popup.into_string().expect("UTF-8"))
    }

    #[test]
    fn a_message_is_refused_until_a_screen_that_can_show_it_opens() {
        let outbox = Outbox::new();
        assert_eq!(
            outbox.post(message("menu only", None)),
            Err("the main menu cannot show it in this run")
        );
        assert_eq!(
            outbox.post(message("either", Some("line"))),
            Err("neither the main menu nor a world's alert line can show it in this run")
        );
        assert!(!outbox.is_open(Screen::World));
        outbox.open(Screen::World, None);
        assert!(outbox.is_open(Screen::World) && !outbox.is_open(Screen::Menu));
        assert_eq!(
            outbox.post(message("menu only", None)),
            Err("the main menu cannot show it in this run"),
            "a world shows only messages with a line"
        );
        assert_eq!(
            outbox.post(message("world", Some("line"))),
            Ok(Waits::World)
        );
        outbox.open(Screen::Menu, None);
        assert_eq!(outbox.post(message("menu", None)), Ok(Waits::Menu));
        assert_eq!(
            outbox.post(message("either", Some("line"))),
            Ok(Waits::Either)
        );
        outbox.close(Screen::World);
        assert!(!outbox.is_open(Screen::World) && outbox.is_open(Screen::Menu));
        assert_eq!(
            outbox.post(message("menu now", Some("line"))),
            Ok(Waits::Menu)
        );
        let popups: Vec<_> = std::iter::from_fn(|| popup_of(outbox.take(Screen::Menu))).collect();
        assert_eq!(popups, ["world", "menu", "either", "menu now"]);
    }

    #[test]
    fn the_menu_takes_the_oldest_and_a_world_the_oldest_with_a_line_each_once() {
        let outbox = Outbox::new();
        outbox.open(Screen::Menu, Some(message("the start's", None)));
        outbox.open(Screen::World, None);
        for (popup, alert) in [
            ("needs a setup", None),
            ("downloaded", Some("downloaded line")),
            ("later", None),
            ("downloaded again", Some("again line")),
        ] {
            outbox.post(message(popup, alert)).expect("open");
        }
        let world = outbox.take(Screen::World).expect("one with a line");
        assert_eq!(world.alert.as_deref(), Some(c"downloaded line"));
        assert_eq!(
            popup_of(outbox.take(Screen::Menu)).as_deref(),
            Some("the start's")
        );
        assert_eq!(
            popup_of(outbox.take(Screen::Menu)).as_deref(),
            Some("needs a setup")
        );
        assert_eq!(
            popup_of(outbox.take(Screen::World)).as_deref(),
            Some("downloaded again")
        );
        assert!(
            outbox.take(Screen::World).is_none(),
            "none with a line left"
        );
        assert_eq!(
            popup_of(outbox.take(Screen::Menu)).as_deref(),
            Some("later")
        );
        assert!(outbox.take(Screen::Menu).is_none());
    }

    #[test]
    fn the_first_message_of_an_opening_goes_before_those_already_posted() {
        let outbox = Outbox::new();
        outbox.open(Screen::World, None);
        outbox
            .post(message("posted first", Some("line")))
            .expect("open");
        outbox.open(Screen::Menu, Some(message("the start's", None)));
        assert_eq!(
            popup_of(outbox.take(Screen::Menu)).as_deref(),
            Some("the start's")
        );
    }

    #[test]
    fn a_message_that_waits_takes_new_words_in_its_place_and_one_taken_keeps_its_own() {
        let outbox = Outbox::new();
        outbox.open(Screen::Menu, [message("said", None), message("next", None)]);
        outbox.reword(c"not there", c"new".to_owned(), None);
        outbox.reword(c"said", c"now".to_owned(), Some(c"now?".to_owned()));
        assert!(
            outbox.post(message("now", None)).is_err(),
            "its new words are known"
        );
        let now = outbox.take(Screen::Menu).expect("the reworded one");
        assert_eq!(now.question.as_deref(), Some(c"now?"));
        assert_eq!(
            popup_of(Some(now)).as_deref(),
            Some("now"),
            "before the next one"
        );
        outbox.reword(c"now", c"too late".to_owned(), None);
        assert!(outbox.post(message("now", None)).is_err());
        assert_eq!(popup_of(outbox.take(Screen::Menu)).as_deref(), Some("next"));
    }

    #[test]
    fn the_same_words_are_put_in_line_once_in_a_run_and_openings_keep_their_order() {
        let outbox = Outbox::new();
        outbox.open(Screen::World, None);
        outbox.post(message("posted", Some("line"))).expect("open");
        outbox.open(
            Screen::Menu,
            [
                message("left without OK", None),
                message("the start's", None),
                message("left without OK", None),
                message("posted", None),
            ],
        );
        assert_eq!(
            outbox.post(message("the start's", None)),
            Err("the same words were shown or wait already in this run")
        );
        let popups: Vec<_> = std::iter::from_fn(|| popup_of(outbox.take(Screen::Menu))).collect();
        assert_eq!(popups, ["left without OK", "the start's", "posted"]);
        assert_eq!(
            outbox.post(message("posted", Some("line"))),
            Err("the same words were shown or wait already in this run"),
            "taken is still known"
        );
        assert_eq!(outbox.post(message("new words", None)), Ok(Waits::Menu));
    }

    #[test]
    fn the_main_thread_takes_nothing_while_another_thread_holds_the_line_and_what_it_runs_is_run_once()
     {
        let outbox = Outbox::new();
        outbox.open(Screen::Menu, None);
        let runs = Arc::new(AtomicU32::new(0));
        let counted = Arc::clone(&runs);
        let mut posted = message("counted", None);
        posted.shown = Some(Box::new(move || {
            counted.fetch_add(1, Ordering::Relaxed);
        }));
        outbox.post(posted).expect("open");
        {
            let _held = outbox.lock();
            assert!(outbox.take(Screen::Menu).is_none(), "the line is held");
        }
        let taken = outbox.take(Screen::Menu).expect("free again");
        assert_eq!(runs.load(Ordering::Relaxed), 0);
        outbox.shown(&taken.popup);
        outbox.shown(&taken.popup);
        assert_eq!(runs.load(Ordering::Relaxed), 1, "once");
    }

    #[test]
    fn a_notice_shown_again_takes_what_the_same_words_run_before_or_after_it_is_shown() {
        for shown_first in [false, true] {
            let outbox = Outbox::new();
            outbox.open(Screen::Menu, Some(message("left without OK", None)));
            let runs = Arc::new(AtomicU32::new(0));
            let counted = Arc::clone(&runs);
            let mut posted = message("left without OK", None);
            posted.shown = Some(Box::new(move || {
                counted.fetch_add(1, Ordering::Relaxed);
            }));
            if shown_first {
                outbox.shown(c"left without OK");
            }
            assert!(outbox.post(posted).is_err());
            assert_eq!(runs.load(Ordering::Relaxed), u32::from(shown_first));
            outbox.shown(c"left without OK");
            assert_eq!(runs.load(Ordering::Relaxed), 1);
        }
    }
}
