//! The player's Workshop subscriptions, handled on the game's thread. They are read from the main menu
//! (`hooks::main_menu` calls `after_update` after each menu update), logged once with their authors' names, and kept
//! for the Workshop section of the MODS panel. The panel reads them with `snapshot` and, through `ask`, requests the
//! player's vote on an item, a new vote, an unsubscribe or a page in the Steam overlay. `service` does the work over
//! the game's own Steam client (`steam::ugc`).

mod service;

use std::panic::{self, AssertUnwindSafe};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

use retrofit_ugc::reading::Subscriptions;

use self::service::Service;
pub use self::service::{Ask, Listing, Snapshot};
use crate::log;
use crate::steam::ugc::GameSteam;

static STATE: Mutex<State> = Mutex::new(State::NotStarted);

enum State {
    NotStarted,
    Running(Box<Service<GameSteam>>),
    /// No Steam to read from; the reason as the panel shows it.
    Off(String),
}

/// Runs after each main menu update, on the game's thread.
pub fn after_update() {
    let Ok(mut state) = STATE.try_lock() else {
        return;
    };
    // Steam's flat API is `extern "C"`, so only a panic of our own can unwind here; it ends the Workshop for the run.
    let lines = match panic::catch_unwind(AssertUnwindSafe(|| advance(&mut state))) {
        Ok(lines) => lines,
        Err(_) => {
            *state = State::Off("Retrofit's Workshop reading stopped".to_owned());
            vec!["workshop list: stopped by a panic".to_owned()]
        }
    };
    for line in lines {
        log::line(&line);
    }
}

/// What the panel currently knows about the Workshop.
pub fn snapshot() -> Snapshot {
    let state = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    match &*state {
        State::NotStarted => Snapshot::default(),
        State::Running(service) => service.snapshot(),
        State::Off(why) => Snapshot {
            listing: Listing::Failed(why.clone()),
            ..Snapshot::default()
        },
    }
}

/// Carries out a panel request, on the game's thread.
pub fn ask(ask: Ask) {
    let mut state = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    let State::Running(service) = &mut *state else {
        return;
    };
    match panic::catch_unwind(AssertUnwindSafe(|| service.ask(ask, now_ms()))) {
        Ok(lines) => lines.iter().for_each(|line| log::line(line)),
        Err(_) => {
            *state = State::Off("Retrofit's Workshop reading stopped".to_owned());
            log::line("workshop: stopped by a panic");
        }
    }
}

fn advance(state: &mut State) -> Vec<String> {
    match state {
        State::NotStarted => match GameSteam::find() {
            Ok(steam) => {
                let mut service = Box::new(Service::new(steam));
                let lines = service.step(now_ms());
                *state = State::Running(service);
                lines
            }
            Err(why) => {
                let line = format!("workshop list: not read: {why}");
                *state = State::Off(format!("Steam is not there: {why}"));
                vec![line]
            }
        },
        State::Running(service) => service.step(now_ms()),
        State::Off(_) => Vec::new(),
    }
}

/// Milliseconds since the Workshop was first queried in this process.
fn now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    let elapsed = START.get_or_init(Instant::now).elapsed();
    u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
}

/// The log lines for a reading: the counts, then one line per item with its author's name or Steam ID.
fn lines(found: &Subscriptions) -> Vec<String> {
    let unread = if found.unread > 0 {
        format!(", {} unreadable", found.unread)
    } else {
        String::new()
    };
    let counted = found
        .counted
        .map_or_else(|| "?".to_owned(), |counted| counted.to_string());
    let mut lines = vec![format!(
        "workshop list: {} subscribed item(s) in {} ms{unread}; Steam counts {} in the query, {counted} subscribed",
        found.items.len(),
        found.listed_ms,
        found.total,
    )];
    for item in &found.items {
        let author = found
            .authors
            .get(&item.owner)
            .map_or_else(|| item.owner.to_string(), |name| plain(name));
        lines.push(format!(
            "  {} \"{}\" by {author}, subscribed {}, updated {}, +{} -{}{}",
            item.id,
            plain(&item.title),
            item.subscribed,
            item.updated,
            item.votes_up,
            item.votes_down,
            item.preview_url.as_ref().map_or("", |_| ", preview")
        ));
    }
    lines
}

// Steam text made fit for one log line: control characters become spaces.
fn plain(text: &str) -> String {
    text.chars()
        .map(|char| if char.is_control() { ' ' } else { char })
        .collect()
}

#[cfg(test)]
mod tests;
