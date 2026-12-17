//! Runs the action the player chose on its own thread, so the window keeps painting. The thread checks that the folder
//! is still as its page listed, makes the changes, and works out what can be done about a failure. Events reach the
//! window through a channel, with a wake-up posted to its message queue.

use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread::{self, JoinHandle};

use retrofit_installer::apply::{self, Progress};
use retrofit_installer::game::{self, Game};
use retrofit_installer::plan::{self, Action, Payload};
use retrofit_installer::survey::Survey;
use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};

use crate::pages::{self, Page, Remedy, Working};
use crate::shell;
use crate::subscription;
use crate::ui::{self, Waker};

/// An action and everything it needs to run.
pub struct Job {
    pub action: Action,
    /// The step label of the page the action was chosen on; the pages after it keep it.
    pub tab: &'static str,
    pub payload: Payload<'static>,
    pub game: Game,
    /// The changes that page listed.
    pub offered: Option<Vec<String>>,
    pub elevated: bool,
}

pub enum Event {
    /// The folder is still as its page listed, and the changes start.
    Started(Working),
    Progress(Progress),
    /// The page after the action: its result, or what stopped it. The last event.
    Finished(Page),
    /// The action stopped on an internal error. The last event.
    Panicked(String),
}

impl Event {
    fn is_last(&self) -> bool {
        matches!(self, Self::Finished(_) | Self::Panicked(_))
    }
}

/// An action running on its thread.
pub struct Running {
    events: Receiver<Event>,
    thread: JoinHandle<()>,
}

/// Starts `job` on its own thread; `waker` wakes the window once per event sent.
pub fn start(job: Job, waker: Waker) -> io::Result<Running> {
    let (sender, events) = mpsc::channel();
    let thread = thread::Builder::new()
        .name("retrofit-action".to_owned())
        .spawn(move || {
            let send = |event| {
                // Once the window has closed on an internal error, events go nowhere, but the action still finishes
                // or rolls back.
                if sender.send(event).is_ok() {
                    waker.wake();
                }
            };
            let last = match panic::catch_unwind(AssertUnwindSafe(|| act(&job, &send))) {
                Ok(page) => Event::Finished(page),
                Err(payload) => Event::Panicked(ui::panic_message(payload.as_ref())),
            };
            send(last);
        })?;
    Ok(Running { events, thread })
}

impl Running {
    /// The events sent since the last call. A thread that ended without its last event counts as panicked.
    pub fn take(&self) -> Vec<Event> {
        let mut events = Vec::new();
        loop {
            match self.events.try_recv() {
                Ok(event) => events.push(event),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if !events.last().is_some_and(Event::is_last) {
                        events.push(Event::Panicked(
                            "the action stopped without a result".to_owned(),
                        ));
                    }
                    break;
                }
            }
        }
        events
    }

    /// Joins the thread, which is ending once it has sent its last event.
    pub fn finish(self) {
        // Its body catches every panic, so the join has nothing to report.
        let _ = self.thread.join();
    }
}

// The page after the action. The game is checked first; a process list that cannot be read does not stop the action,
// since a locked file fails its step and the step rolls back.
fn act(job: &Job, send: &dyn Fn(Event)) -> Page {
    let Job {
        action,
        tab,
        payload,
        game,
        offered,
        elevated,
    } = job;
    if game::running().unwrap_or(false) {
        return pages::running(tab, *action);
    }
    let release = game.release();
    let survey = match Survey::of(&release) {
        Ok(survey) => survey,
        Err(error) => return pages::unreadable(&format!("{error:#}")),
    };
    let plan = match plan::plan(&survey, payload, *action) {
        // The player agreed to the changes the page listed. If the folder has changed since, its page is drawn again
        // with what the action would do now or what stands in its way.
        Ok(plan) if offered.as_deref() == Some(pages::note(&plan).as_slice()) => plan,
        Ok(_) | Err(_) => {
            return pages::status(
                game.folder(),
                &survey,
                payload,
                *elevated,
                subscription::of(game),
            );
        }
    };
    send(Event::Started(pages::working(
        tab,
        *action,
        payload.version,
        &plan,
    )));
    match apply::apply(&release, &plan, |progress| send(Event::Progress(progress))) {
        Ok(()) => pages::after(
            tab,
            *action,
            payload.version,
            &plan.notes,
            subscription::of(game),
            *elevated,
        ),
        Err(failure) => pages::failed(tab, *action, &failure, remedy(&failure.error, &release)),
    }
}

// What can be done about a failed step. The game is checked again: it may have started while the setup ran.
fn remedy(error: &io::Error, release: &Path) -> Remedy {
    // The standard library leaves these two uncategorized.
    let held = [ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION].map(|code| code as i32);
    if game::running().unwrap_or(false) {
        Remedy::CloseGame
    } else if error.kind() == io::ErrorKind::PermissionDenied {
        // A read-only file or one held open is denied too, and running as administrator changes neither.
        if !shell::is_administrator() && apply::only_administrators_may_write(release) {
            Remedy::Elevate
        } else {
            Remedy::FreeFile
        }
    } else if error
        .raw_os_error()
        .is_some_and(|code| held.contains(&code))
    {
        Remedy::FreeFile
    } else {
        Remedy::Retry
    }
}
