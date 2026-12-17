//! The log line the loader writes about the core version it starts (one of `abi::Started::notes`), and the core's
//! parser for it.
//!
//! The core uses the line for its main menu notices when a version is new or has been rolled back. Both sides share one
//! formatter, and the parser accepts only what that formatter writes, so the loader and the core of one version cannot
//! drift apart. A line the core does not recognise, such as one from another version's loader, reads as no arrival:
//! the log keeps it and the menu says nothing.

use crate::slots::{GaveWay, Slots};
use crate::trial;
use crate::version::Version;

// Rollback reasons that still hold after the start that recorded them; these are shown to the player.
const TOLD: [GaveWay; 4] = [
    GaveWay::Crashed,
    GaveWay::Damaged,
    GaveWay::Stalled,
    GaveWay::Refused,
];

/// What the loader decided about the version it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrival {
    /// Nothing in slots.txt changed.
    Running,
    /// The version's first start in this install.
    New,
    /// The previously current version `failed` was rolled back at this start, and the running version replaced it.
    BackFrom { failed: Version, why: GaveWay },
}

impl Arrival {
    /// Builds the arrival from what `Slots::start` returns: the slots to write and the rolled-back version, if any. A
    /// write without a rollback is a version's first start.
    pub fn of(write: Option<&Slots>, gave_way: Option<(Version, GaveWay)>) -> Self {
        match (gave_way, write) {
            (Some((failed, why)), _) => Self::BackFrom { failed, why },
            (None, Some(_)) => Self::New,
            (None, None) => Self::Running,
        }
    }
}

/// The log line for loader `loader` starting the core of `version`.
pub fn line(loader: &str, version: Version, arrival: Arrival) -> String {
    let running = format!("loader {loader}: core {version}");
    match arrival {
        Arrival::BackFrom { failed, why } => {
            let why = match why {
                GaveWay::Crashed => "it faulted in its own code".to_owned(),
                GaveWay::Damaged => format!("its file does not match {}", crate::slots::FILE),
                GaveWay::Stalled => trial::reason(),
                GaveWay::Refused => "Windows would not load it".to_owned(),
                // Reads back as no arrival: the next start runs `failed` again, so the player is told nothing.
                GaveWay::Unread => {
                    return format!("{running}, as {failed}'s file could not be read this time");
                }
            };
            format!("{running}, back from {failed}: {why}; {failed} is not applied again")
        }
        Arrival::New => format!("{running}, new here"),
        Arrival::Running => running,
    }
}

/// The arrival recorded by the loader line among `notes`, or `None` when no note is such a line.
pub fn arrival_in(notes: &[String]) -> Option<Arrival> {
    notes.iter().find_map(|note| read(note))
}

// Formats every arrival the line could describe and compares each with the whole line, so only text `line` writes is
// accepted.
fn read(note: &str) -> Option<Arrival> {
    let (loader, rest) = note.strip_prefix("loader ")?.split_once(": core ")?;
    let (version, rest) = rest.split_once(',').unwrap_or((rest, ""));
    let version: Version = version.parse().ok()?;
    let failed = rest
        .strip_prefix(" back from ")
        .and_then(|rest| rest.split_once(':'))
        .and_then(|(failed, _)| failed.parse::<Version>().ok());
    let gave_way = failed
        .into_iter()
        .flat_map(|failed| TOLD.map(|why| Arrival::BackFrom { failed, why }));
    [Arrival::Running, Arrival::New]
        .into_iter()
        .chain(gave_way)
        .find(|arrival| line(loader, version, *arrival) == note)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slots::Slot;

    fn version(text: &str) -> Version {
        text.parse().expect("a version")
    }

    fn slots() -> Slots {
        Slots::installed(Slot {
            version: version("0.4.1"),
            sha256: "0".repeat(64),
        })
    }

    #[test]
    fn the_loaders_decision_names_its_arrival() {
        let failed = version("0.4.2");
        assert_eq!(
            Arrival::of(Some(&slots()), Some((failed, GaveWay::Crashed))),
            Arrival::BackFrom {
                failed,
                why: GaveWay::Crashed
            }
        );
        assert_eq!(Arrival::of(Some(&slots()), None), Arrival::New);
        assert_eq!(Arrival::of(None, None), Arrival::Running);
    }

    #[test]
    fn every_line_the_loader_writes_reads_back_as_its_arrival() {
        let failed = version("0.4.2");
        let mut arrivals = vec![Arrival::Running, Arrival::New];
        arrivals.extend(TOLD.map(|why| Arrival::BackFrom { failed, why }));
        for arrival in arrivals {
            let note = line("0.4.0", version("0.4.1"), arrival);
            assert_eq!(read(&note), Some(arrival), "{note}");
        }
        let passing = Arrival::BackFrom {
            failed,
            why: GaveWay::Unread,
        };
        assert_eq!(read(&line("0.4.0", version("0.4.1"), passing)), None);
    }

    #[test]
    fn the_lines_say_what_the_log_has_always_said() {
        assert_eq!(
            line(
                "0.4.0",
                version("0.4.1"),
                Arrival::BackFrom {
                    failed: version("0.4.2"),
                    why: GaveWay::Crashed
                }
            ),
            "loader 0.4.0: core 0.4.1, back from 0.4.2: it faulted in its own code; 0.4.2 is not applied again"
        );
        assert_eq!(
            line(
                "0.4.0",
                version("0.4.1"),
                Arrival::BackFrom {
                    failed: version("0.4.2"),
                    why: GaveWay::Damaged
                }
            ),
            "loader 0.4.0: core 0.4.1, back from 0.4.2: its file does not match slots.txt; 0.4.2 is not applied again"
        );
        assert_eq!(
            line(
                "0.4.0",
                version("0.4.1"),
                Arrival::BackFrom {
                    failed: version("0.4.2"),
                    why: GaveWay::Stalled
                }
            ),
            "loader 0.4.0: core 0.4.1, back from 0.4.2: the game did not get to its main menu in 3 starts in a row; \
             0.4.2 is not applied again"
        );
        assert_eq!(
            line("0.5.3", version("0.5.3"), Arrival::New),
            "loader 0.5.3: core 0.5.3, new here"
        );
        assert_eq!(
            line("0.4.0", version("0.4.1"), Arrival::Running),
            "loader 0.4.0: core 0.4.1"
        );
    }

    #[test]
    fn other_notes_and_altered_lines_say_no_arrival() {
        let new_here = line("0.5.3", version("0.5.3"), Arrival::New);
        for note in [
            "loader: slots.txt read, the core checked and loaded in 1.2 ms".to_owned(),
            format!("{new_here}."),
            format!(" {new_here}"),
            format!("{new_here}: soon"),
            new_here.replace("core 0.5.3", "core 0.5"),
            new_here.replace("core 0.5.3", "core 0.5.03"),
            String::new(),
        ] {
            assert_eq!(read(&note), None, "{note:?}");
        }
        assert_eq!(
            arrival_in(&["loader: timing".to_owned(), new_here]),
            Some(Arrival::New)
        );
        assert_eq!(arrival_in(&[]), None);
    }
}
