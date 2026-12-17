//! Watches the Workshop item while the game runs. Steam leaves a subscribed item as it was when the game started, so
//! the updater reads the item's folder at once, then every few minutes asks Steam to update the item and reads it
//! again a minute later. A look's line is logged only when it differs from the previous one. The watch ends with the
//! look that stages a newer version, finds one that needs the setup, or finds nothing that can change during this run.

use std::time::Duration;

use super::{Look, Then};

/// Time between two looks.
pub const PERIOD: Duration = Duration::from_secs(5 * 60);
/// Time from the request to Steam to the next look. A core is a few MB, which Steam fetched within five seconds in
/// testing.
pub const SETTLE: Duration = Duration::from_secs(60);

/// Calls `look` until a look ends with something other than [`Then::LookAgain`], and returns that. Between looks it
/// waits with `wait` and asks Steam for an update with `request`. Log lines go to `say`.
pub fn watch(
    mut look: impl FnMut() -> Look,
    mut request: impl FnMut() -> Result<(), String>,
    mut wait: impl FnMut(Duration),
    mut say: impl FnMut(&str),
) -> Then {
    let mut said = String::new();
    let mut turned_down: Option<String> = None;
    loop {
        let Look { line, then } = look();
        if line != said {
            say(&line);
            said = line;
        }
        if then != Then::LookAgain {
            return then;
        }
        wait(PERIOD - SETTLE);
        match request() {
            Ok(()) => turned_down = None,
            Err(why) => {
                if turned_down.as_ref() != Some(&why) {
                    say(&format!(
                        "auto-update: Steam not asked to update the Workshop item ({why}); the looks read what Steam \
                         brought before"
                    ));
                }
                turned_down = Some(why);
            }
        }
        wait(SETTLE);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use retrofit_update::version::Version;

    use super::*;

    #[derive(Debug, PartialEq, Eq)]
    enum Event {
        Look,
        Wait(Duration),
        Request,
        Say(String),
    }

    fn version(text: &str) -> Version {
        text.parse().expect("a version")
    }

    fn look(line: &str, then: Then) -> Look {
        Look {
            line: line.to_owned(),
            then,
        }
    }

    /// Runs the watch over `looks` with Steam answering `requests` in turn; returns how it ended and what happened.
    fn run(looks: Vec<Look>, requests: Vec<Result<(), String>>) -> (Then, Vec<Event>) {
        let events = RefCell::new(Vec::new());
        let mut looks = VecDeque::from(looks);
        let mut requests = VecDeque::from(requests);
        let ended = watch(
            || {
                events.borrow_mut().push(Event::Look);
                looks.pop_front().expect("no look past the last")
            },
            || {
                events.borrow_mut().push(Event::Request);
                requests.pop_front().unwrap_or(Ok(()))
            },
            |time| events.borrow_mut().push(Event::Wait(time)),
            |line| events.borrow_mut().push(Event::Say(line.to_owned())),
        );
        (ended, events.into_inner())
    }

    fn say(line: &str) -> Event {
        Event::Say(line.to_owned())
    }

    #[test]
    fn the_first_look_is_at_once_and_each_next_one_a_minute_after_steam_is_asked() {
        let (ended, events) = run(
            vec![
                look("auto-update: 0.4.1 is the newest", Then::LookAgain),
                look("auto-update: 0.4.2 copied", Then::Staged(version("0.4.2"))),
            ],
            vec![],
        );
        assert_eq!(ended, Then::Staged(version("0.4.2")));
        assert_eq!(
            events,
            [
                Event::Look,
                say("auto-update: 0.4.1 is the newest"),
                Event::Wait(Duration::from_secs(240)),
                Event::Request,
                Event::Wait(Duration::from_secs(60)),
                Event::Look,
                say("auto-update: 0.4.2 copied"),
            ]
        );
    }

    #[test]
    fn a_line_is_said_only_when_it_changes() {
        let (ended, events) = run(
            vec![
                look("newest", Then::LookAgain),
                look("newest", Then::LookAgain),
                look("downloading", Then::LookAgain),
                look("newest", Then::LookAgain),
                look("not this start", Then::Stop),
            ],
            vec![],
        );
        assert_eq!(ended, Then::Stop);
        let said: Vec<&Event> = events
            .iter()
            .filter(|event| matches!(event, Event::Say(_)))
            .collect();
        assert_eq!(
            said,
            [
                &say("newest"),
                &say("downloading"),
                &say("newest"),
                &say("not this start")
            ]
        );
        assert_eq!(events.iter().filter(|e| **e == Event::Look).count(), 5);
    }

    #[test]
    fn a_look_that_stops_or_needs_a_new_setup_ends_the_watch_without_asking_steam() {
        let (ended, events) = run(vec![look("waits", Then::Stop)], vec![]);
        assert_eq!(ended, Then::Stop);
        assert_eq!(events, [Event::Look, say("waits")]);
        let (ended, events) = run(
            vec![look(
                "0.5.0 needs a setup",
                Then::NeedsSetup(version("0.5.0")),
            )],
            vec![],
        );
        assert_eq!(ended, Then::NeedsSetup(version("0.5.0")));
        assert_eq!(events, [Event::Look, say("0.5.0 needs a setup")]);
    }

    #[test]
    fn steam_turning_the_request_down_is_said_once_until_it_changes_and_the_looks_go_on() {
        let refused = || Err("steam_api64.dll is not loaded".to_owned());
        let (ended, events) = run(
            vec![
                look("newest", Then::LookAgain),
                look("newest", Then::LookAgain),
                look("newest", Then::LookAgain),
                look("newest", Then::LookAgain),
                look("staged", Then::Staged(version("0.4.2"))),
            ],
            vec![refused(), refused(), Ok(()), refused()],
        );
        assert_eq!(ended, Then::Staged(version("0.4.2")));
        let turned_down = "auto-update: Steam not asked to update the Workshop item (steam_api64.dll is not loaded); \
                           the looks read what Steam brought before";
        let said: Vec<&Event> = events
            .iter()
            .filter(|event| matches!(event, Event::Say(_)))
            .collect();
        assert_eq!(
            said,
            [
                &say("newest"),
                &say(turned_down),
                &say(turned_down),
                &say("staged")
            ]
        );
    }
}
