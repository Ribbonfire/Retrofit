//! The content of each page in the setup window: its text, rows and commands, built from the state of the game folder
//! and what each action would do there.
//!
//! Nothing here touches the disk or a window; `ui::layout` turns a page into a layout.

mod status;

pub use status::{note, status};

use retrofit_installer::apply::{Failure, Progress};
use retrofit_installer::plan::{Action, Plan};
use retrofit_update::version::Version;

use crate::subscription::{ItemState, Subscription, web_address};

/// The injector's source repository, which the credit links to as its licence requires.
pub const INJECTOR_SOURCE: &str = "https://github.com/QuestionableM/SM-DLL-Injector";
const CREDIT: &str = "Includes SM-DLL-Injector by QuestionableM, GPL-3.0";
const SOURCE: &str = "its source code";
pub const INSTALL: &str = "Install";
const UPDATE: &str = "Update";
const REPAIR: &str = "Repair";
const UNINSTALL: &str = "Uninstall";
const SUBSCRIBE: &str = "Subscribe";
pub const SUBSCRIBE_ON_STEAM: &str = "Subscribe on Steam";
pub const SKIP_FOR_NOW: &str = "Skip for now";
pub const RATE_ON_STEAM: &str = "Rate it on Steam";
const WORKSHOP: &str = "Steam Workshop";
// The Workshop row's value when the item is missing. On a status page with many rows the explanation moves into the
// details.
pub const NOT_SUBSCRIBED: &str = "Not subscribed, Retrofit needs it to run";
// The note under an install that would not change any file.
const NO_CHANGE: &str = "Only writes this setup's record: every file is in place already.";

/// The step row above the page, styled like the game's own: the page's action, then Done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tab {
    pub action: &'static str,
    /// The action has run, so Done is the highlighted step.
    pub done: bool,
}

impl Tab {
    const fn on(action: &'static str) -> Self {
        Self {
            action,
            done: false,
        }
    }
}

/// The word at the end of a row: the item's state, or what the offered action does to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Found,
    Adds,
    InPlace,
    Update,
    Repair,
    Missing,
    Other,
}

/// Whether a state reads as good news, a neutral note or a problem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Plain,
    Bad,
}

impl State {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Found => "Found",
            Self::Adds => "Adds",
            Self::InPlace => "In place",
            Self::Update => "Update",
            Self::Repair => "Repair",
            Self::Missing => "Missing",
            Self::Other => "Other",
        }
    }

    pub const fn tone(self) -> Tone {
        match self {
            Self::Found | Self::InPlace | Self::Update => Tone::Good,
            Self::Adds => Tone::Plain,
            Self::Repair | Self::Missing | Self::Other => Tone::Bad,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Run(Action),
    ChooseFolder,
    /// Restart the setup as administrator on the same game folder.
    Elevate,
    /// Open the Workshop item's page in Steam to subscribe, then wait until Steam has the item.
    Subscribe,
    /// Continue without the Workshop item.
    Skip,
    /// Open the Workshop item's page in Steam to rate it.
    Rate,
}

/// A command on the page: its label and the note lines under it describing what it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub choice: Choice,
    pub label: String,
    pub note: Vec<String>,
}

/// One row of the game folder's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub label: &'static str,
    pub value: String,
    pub state: Option<State>,
}

/// The credit for the bundled injector, required by its licence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credit {
    pub text: &'static str,
    pub source: Source,
}

/// How the credit points to the injector's source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A link with this label that opens [`INJECTOR_SOURCE`].
    Link(&'static str),
    /// The address as plain text, for a setup running as administrator, where a link would start the browser as
    /// administrator too.
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub tab: Tab,
    /// The page's headline.
    pub lead: String,
    /// Whatever blocks the action, shown apart from the rest: a refusal, a failure, a running game.
    pub notice: Option<String>,
    pub rows: Vec<Row>,
    pub paragraphs: Vec<String>,
    pub commands: Vec<Command>,
    pub credit: Option<Credit>,
}

impl Page {
    /// The command Enter runs: the first one that does not uninstall, skip the Workshop item or ask for a rating, so
    /// Enter never removes Retrofit or leaves it disabled. `None` means Enter closes the window.
    pub fn default_command(&self) -> Option<usize> {
        self.commands.iter().position(|command| {
            !matches!(
                command.choice,
                Choice::Run(Action::Uninstall) | Choice::Skip | Choice::Rate
            )
        })
    }

    /// Whether the page waits for Steam to have the Workshop item and moves on by itself once it does.
    pub fn waits_for_item(&self) -> bool {
        self.commands
            .iter()
            .any(|command| command.choice == Choice::Skip)
    }

    /// One line per command saying how many changes it makes, shown above the listed changes. `None` when no command
    /// lists any.
    pub fn summary(&self) -> Option<String> {
        let sentences: Vec<String> = self
            .commands
            .iter()
            .filter(|command| !command.note.is_empty())
            .map(|command| match command.note.as_slice() {
                [only] if only == NO_CHANGE => {
                    format!("{} only writes this setup's record.", command.label)
                }
                [_] => format!("{} makes 1 change in the game folder.", command.label),
                note => format!(
                    "{} makes {} changes in the game folder.",
                    command.label,
                    note.len()
                ),
            })
            .collect();
        (!sentences.is_empty()).then(|| sentences.join("\n"))
    }

    /// The whole page as plain text for the clipboard: every visible line, each command's note under its label, and
    /// the credit with the address spelled out.
    pub fn text(&self) -> String {
        let rows = (!self.rows.is_empty()).then(|| {
            self.rows
                .iter()
                .map(|row| match row.state {
                    Some(state) => format!("{}: {} ({})", row.label, row.value, state.word()),
                    None => format!("{}: {}", row.label, row.value),
                })
                .collect::<Vec<_>>()
                .join("\n")
        });
        let commands = self.commands.iter().map(|command| {
            [command.label.clone()]
                .into_iter()
                .chain(command.note.iter().map(|line| format!("  {line}")))
                .collect::<Vec<_>>()
                .join("\n")
        });
        let credit = self
            .credit
            .as_ref()
            .map(|credit| format!("{}: {SOURCE} is at {INJECTOR_SOURCE}", credit.text));
        [self.lead.clone()]
            .into_iter()
            .chain(self.notice.clone())
            .chain(rows)
            .chain(self.paragraphs.iter().cloned())
            .chain(commands)
            .chain(credit)
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

/// The page shown while an action runs: the changes listed beforehand, ticked off as they are made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Working {
    pub tab: Tab,
    pub lead: String,
    pub steps: Vec<String>,
    /// How many of `steps` are complete.
    pub done: usize,
    /// The current activity: the step in progress, or the rollback after a failed one.
    pub now: Option<String>,
}

/// The working page for `plan` before its first step. `tab` is the step shown on the page the action was chosen from.
pub fn working(tab: &'static str, action: Action, version: Version, plan: &Plan<'_>) -> Working {
    let lead = match action {
        Action::Install | Action::TakeOver => format!("Installing Retrofit {version}"),
        Action::Uninstall => "Uninstalling Retrofit".to_owned(),
    };
    Working {
        tab: Tab::on(tab),
        lead,
        steps: plan
            .changes()
            .iter()
            .map(|change| capitalized(change))
            .collect(),
        done: 0,
        now: None,
    }
}

impl Working {
    pub fn advance(&mut self, progress: Progress) {
        match progress {
            Progress::Change { done, what } => {
                self.done = done.min(self.steps.len());
                self.now = Some(capitalized(&what));
            }
            Progress::RollingBack { step } => {
                self.now = Some(format!(
                    "Could not {step}: putting the game folder back as it was"
                ));
            }
        }
    }

    /// "3 of 5": the step in progress, counted from one. Empty before the first step and for an empty plan.
    pub fn count(&self) -> String {
        let total = self.steps.len();
        if total == 0 || self.now.is_none() {
            String::new()
        } else {
            format!("{} of {total}", (self.done + 1).min(total))
        }
    }

    /// The page as plain text for the clipboard.
    pub fn text(&self) -> String {
        let steps = self
            .steps
            .iter()
            .enumerate()
            .map(|(at, step)| {
                let mark = if at < self.done { "done" } else { "    " };
                format!("{mark}  {step}")
            })
            .collect::<Vec<_>>()
            .join("\n");
        [Some(self.lead.clone()), self.now.clone(), Some(steps)]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

/// No game folder was found, or the chosen folder holds no game.
pub fn not_found(why: &str) -> Page {
    Page {
        tab: Tab::on(INSTALL),
        lead: "Scrap Mechanic was not found".to_owned(),
        notice: Some(sentence(why)),
        rows: Vec::new(),
        paragraphs: vec![
            "Choose the folder Steam installed the game in, the one holding Release\\ScrapMechanic.exe. Steam \
             shows it under the game's Manage > Browse local files."
                .to_owned(),
        ],
        commands: vec![plain_command(
            Choice::ChooseFolder,
            "Choose the game's folder",
        )],
        credit: None,
    }
}

/// The folder could not be read.
pub fn unreadable(error: &str) -> Page {
    Page {
        tab: Tab::on(INSTALL),
        lead: "The game folder could not be read".to_owned(),
        notice: Some(sentence(error)),
        rows: Vec::new(),
        paragraphs: Vec::new(),
        commands: vec![plain_command(Choice::ChooseFolder, "Choose another folder")],
        credit: None,
    }
}

/// The game is running, so its files cannot change until it is closed. `tab` is the step the previous page showed.
pub fn running(tab: &'static str, action: Action) -> Page {
    Page {
        tab: Tab::on(tab),
        lead: "Close Scrap Mechanic first".to_owned(),
        notice: Some(
            "The game is running and holds its files open. Close it, then try again.".to_owned(),
        ),
        rows: Vec::new(),
        paragraphs: Vec::new(),
        commands: vec![plain_command(Choice::Run(action), "Try again")],
        credit: None,
    }
}

/// The action completed.
pub fn done(tab: &'static str, action: Action, version: Version, notes: &[String]) -> Page {
    let (lead, first) = match action {
        Action::Install | Action::TakeOver => (
            format!("Retrofit {version} is installed"),
            "Start Scrap Mechanic through Steam as usual. The MODS button in the main menu switches Retrofit's \
             parts, and \"Keep Advanced (Retrofit)\" is in Options > Gameplay, under Physics Quality.",
        ),
        Action::Uninstall => (
            "Retrofit is uninstalled".to_owned(),
            "Scrap Mechanic starts without it from now on.",
        ),
    };
    let mut paragraphs = vec![first.to_owned()];
    paragraphs.extend(notes.iter().cloned());
    Page {
        tab: Tab {
            action: tab,
            done: true,
        },
        lead,
        notice: None,
        rows: Vec::new(),
        paragraphs,
        commands: Vec::new(),
        credit: None,
    }
}

/// The page after a completed action, including what is left to do about the Workshop item when the build is bound
/// to one.
pub fn after(
    tab: &'static str,
    action: Action,
    version: Version,
    notes: &[String],
    subscription: Option<Subscription>,
    elevated: bool,
) -> Page {
    match (action, subscription) {
        (_, None) => done(tab, action, version, notes),
        (Action::Uninstall, Some(subscription)) => {
            let mut page = done(tab, action, version, notes);
            if subscription.state.counts() {
                page.paragraphs.push(format!(
                    "Its Steam Workshop item stays subscribed until you unsubscribe on its page: {}.",
                    web_address(subscription.item)
                ));
            }
            page
        }
        (_, Some(subscription)) if subscription.state.counts() => {
            subscribed(tab, version, notes, subscription.item, elevated)
        }
        (_, Some(subscription)) => subscribe(version, subscription, notes, elevated),
    }
}

/// Retrofit is installed, but Steam does not have its Workshop item or has a copy this setup refuses. Explains what
/// the item is for and how to subscribe (or resubscribe), then waits and moves on by itself once Steam has the item.
/// Running as administrator, the setup does not open Steam, since a Steam started from it would run as administrator
/// too; the address is written out instead.
pub fn subscribe(
    version: Version,
    subscription: Subscription,
    notes: &[String],
    elevated: bool,
) -> Page {
    let address = web_address(subscription.item);
    let refused = subscription.state == ItemState::Refused;
    let mut paragraphs = vec![format!(
        "Retrofit {version} is installed. It runs only while you are subscribed to its Steam Workshop item, which is \
         also where its updates come from."
    )];
    paragraphs.extend(notes.iter().cloned());
    let how = if refused {
        "Steam's copy of the item is not one this setup accepts: unsubscribe on its page and subscribe again, and \
         Steam downloads it afresh"
    } else {
        "Subscribe on the item's page"
    };
    paragraphs.push(if elevated {
        format!(
            "{how}. This setup runs as administrator, so it does not open Steam itself: the page is at {address}. \
             This page goes on by itself once Steam has the item."
        )
    } else {
        format!(
            "{how}. This page goes on by itself once Steam has the item. If Steam does not open, the page is at \
             {address}."
        )
    });
    let mut commands = Vec::new();
    if !elevated {
        commands.push(plain_command(Choice::Subscribe, SUBSCRIBE_ON_STEAM));
    }
    commands.push(plain_command(Choice::Skip, SKIP_FOR_NOW));
    Page {
        tab: Tab::on(SUBSCRIBE),
        lead: "One more step: subscribe on Steam".to_owned(),
        notice: None,
        rows: Vec::new(),
        paragraphs,
        commands,
        credit: None,
    }
}

/// Retrofit is installed and Steam has its Workshop item: the final page, with one low-key offer to rate the item.
pub fn subscribed(
    tab: &'static str,
    version: Version,
    notes: &[String],
    item: u64,
    elevated: bool,
) -> Page {
    let mut page = done(tab, Action::Install, version, notes);
    let page_named = if elevated {
        format!("its page ({})", web_address(item))
    } else {
        "its page there".to_owned()
    };
    page.paragraphs.push(format!(
        "Its Steam Workshop item is subscribed, so Steam keeps Retrofit up to date. If Retrofit helps you, a thumbs up \
         on {page_named} helps other players find it."
    ));
    if !elevated {
        page.commands
            .push(plain_command(Choice::Rate, RATE_ON_STEAM));
    }
    page
}

/// The player skipped the Workshop item: Retrofit stays off, and the page says where to subscribe later.
pub fn unsubscribed(version: Version, item: u64) -> Page {
    Page {
        tab: Tab {
            action: SUBSCRIBE,
            done: true,
        },
        lead: format!("Retrofit {version} is installed"),
        notice: Some("It stays off until you subscribe to its Steam Workshop item.".to_owned()),
        rows: Vec::new(),
        paragraphs: vec![format!(
            "Subscribe any time at {}, or run this setup again. The game picks the item up at its next start.",
            web_address(item)
        )],
        commands: Vec::new(),
        credit: None,
    }
}

/// What a failure page offers, depending on what stopped the action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remedy {
    /// This account may not change the game folder; restart as administrator.
    Elevate,
    /// The game was started while the setup was running.
    CloseGame,
    /// A file is read-only or held open by another program.
    FreeFile,
    Retry,
}

/// The action failed at one of its steps.
pub fn failed(tab: &'static str, action: Action, failure: &Failure, remedy: Remedy) -> Page {
    let what = match action {
        Action::Install | Action::TakeOver => "installed",
        Action::Uninstall => "uninstalled",
    };
    let hint = match remedy {
        Remedy::CloseGame => {
            Some("Scrap Mechanic was started while the setup ran. Close it, then try again.")
        }
        Remedy::FreeFile => Some(
            "A file in the game folder is read-only, or another program has it open (an antivirus scan holds a new \
             file for a moment). Try again; if it fails the same way, close that program, or clear the file's \
             Read-only box in its Properties.",
        ),
        Remedy::Elevate | Remedy::Retry => None,
    };
    let command = if remedy == Remedy::Elevate {
        Command {
            choice: Choice::Elevate,
            label: "Run this setup as administrator".to_owned(),
            note: vec!["This game folder lets only administrators change it.".to_owned()],
        }
    } else {
        plain_command(Choice::Run(action), "Try again")
    };
    Page {
        tab: Tab::on(tab),
        lead: format!("Retrofit could not be {what}"),
        notice: Some(failure.to_string()),
        rows: Vec::new(),
        paragraphs: hint.map(str::to_owned).into_iter().collect(),
        commands: vec![command],
        credit: None,
    }
}

/// Restarting the setup as administrator failed.
pub fn not_restarted(error: &str) -> Page {
    Page {
        tab: Tab::on(INSTALL),
        lead: "The setup could not start as administrator".to_owned(),
        notice: Some(sentence(error)),
        rows: Vec::new(),
        paragraphs: Vec::new(),
        commands: Vec::new(),
        credit: None,
    }
}

fn plain_command(choice: Choice, label: &str) -> Command {
    Command {
        choice,
        label: label.to_owned(),
        note: Vec::new(),
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

fn sentence(text: &str) -> String {
    let text = capitalized(text);
    if text.ends_with('.') {
        text
    } else {
        format!("{text}.")
    }
}

#[cfg(test)]
mod tests;
