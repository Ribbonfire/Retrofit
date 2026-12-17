//! The setup's controller. It picks the page the window shows for each choice, runs an action on its own thread while
//! the window shows its steps, and watches for the Workshop item while a page waits for it. Every page shown is kept,
//! so an action runs only if the folder is still as listed on the page the player chose it from.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use retrofit_installer::game::Game;
use retrofit_installer::plan::{Action, Payload};
use retrofit_installer::survey::Survey;
use retrofit_update::workshop;
use windows_sys::Win32::Foundation::HWND;

use crate::action::{self, Event, Job, Running};
use crate::pages::{self, Choice, Page, Working};
use crate::payload;
use crate::shell;
use crate::subscription::{self, Watch};
use crate::ui::{self, Screen, Waker};

/// Shows the window for `game`, or for the game Steam knows about, until the player closes it.
pub fn run(game: Option<PathBuf>) -> Result<()> {
    let payload = payload::payload()?;
    let elevated = shell::is_administrator();
    let (game, first) = match game.map_or_else(Game::find, |folder| Game::at(&folder)) {
        Ok(game) => {
            let page = status(&game, &payload, elevated);
            (Some(game), page)
        }
        Err(error) => (None, pages::not_found(&format!("{error:#}"))),
    };
    let controller = Controller {
        window: RefCell::new(Window {
            payload,
            elevated,
            game,
            item: workshop::ITEM,
            shown: vec![first],
            running: None,
            working: None,
            watch: None,
        }),
    };
    let result = ui::run(&format!("Retrofit {} setup", payload::VERSION), &controller);
    // If the window closed on an internal error, the action still finishes or rolls back before the process exits.
    if let Some(running) = controller.window.borrow_mut().running.take() {
        running.finish();
    }
    result.map_err(|message| anyhow!(message))
}

struct Window {
    payload: Payload<'static>,
    /// Whether the setup runs as administrator.
    elevated: bool,
    game: Option<Game>,
    /// The Workshop item this build is bound to.
    item: Option<u64>,
    /// Every page shown, the current one last.
    shown: Vec<Page>,
    running: Option<Running>,
    /// The running action's steps, once its changes have started.
    working: Option<Working>,
    /// Polls for the Workshop item while the page shown waits for it.
    watch: Option<Watch>,
}

impl Window {
    /// The Workshop item's page in Steam, unless the setup runs as administrator: opening it then would start Steam
    /// elevated too.
    fn item_page(&self) -> Option<String> {
        self.item
            .filter(|_| !self.elevated)
            .map(subscription::steam_url)
    }

    // Starts a watch while `page` waits for the item, and drops it once a page does not.
    fn watch_for(&mut self, page: &Page, waker: Waker) {
        if !page.waits_for_item() {
            self.watch = None;
        } else if self.watch.is_none()
            && let (Some(game), Some(item)) = (&self.game, self.item)
        {
            // Without the thread, the page still offers to continue without the item.
            self.watch = Watch::start(game.listed_release(), item, move || waker.wake()).ok();
        }
    }

    fn choice(&self, index: usize) -> Option<Choice> {
        self.shown
            .last()?
            .commands
            .get(index)
            .map(|command| command.choice)
    }

    fn choose(&mut self, folder: &Path) -> Page {
        match Game::at(folder) {
            Ok(game) => {
                let page = status(&game, &self.payload, self.elevated);
                self.game = Some(game);
                page
            }
            Err(error) => pages::not_found(&format!("{error:#}")),
        }
    }

    fn job(&self, action: Action) -> Option<Job> {
        Some(Job {
            action,
            tab: self.shown.last()?.tab.action,
            payload: self.payload.clone(),
            game: self.game.clone()?,
            offered: self.offered(action).map(<[String]>::to_vec),
            elevated: self.elevated,
        })
    }

    // The changes listed by the last page that offered `action`. "Try again" lists none, so the page before it
    // answers.
    fn offered(&self, action: Action) -> Option<&[String]> {
        self.shown
            .iter()
            .rev()
            .flat_map(|page| &page.commands)
            .find(|command| command.choice == Choice::Run(action) && !command.note.is_empty())
            .map(|command| command.note.as_slice())
    }
}

/// Handles the window's events without holding a borrow of the state while the window works: creating a page's
/// controls, the modal folder picker and the UAC prompt all call back in here re-entrantly.
struct Controller {
    window: RefCell<Window>,
}

impl Controller {
    fn show(&self, dialog: HWND, page: Page) {
        {
            let mut window = self.window.borrow_mut();
            window.watch_for(&page, Waker::new(dialog));
            window.shown.push(page.clone());
        }
        ui::show(dialog, Screen::Page(page));
    }

    // The player chose to subscribe: opens the item's page in Steam, and shows the page that waits for the item unless
    // it is already shown.
    fn subscribe(&self, dialog: HWND) {
        let (url, page) = {
            let window = self.window.borrow();
            let waiting = window.shown.last().is_some_and(Page::waits_for_item);
            let page = window
                .game
                .as_ref()
                .and_then(subscription::of)
                .filter(|_| !waiting)
                .map(|found| pages::subscribe(window.payload.version, found, &[], window.elevated));
            (window.item_page(), page)
        };
        if let Some(url) = url {
            shell::open(dialog, &url);
        }
        if let Some(page) = page {
            self.show(dialog, page);
        }
    }

    // Steam now has the item the page waited for; show the final page.
    fn subscribed(&self, dialog: HWND) {
        let page = {
            let window = self.window.borrow();
            let tab = window
                .shown
                .last()
                .map_or(pages::INSTALL, |page| page.tab.action);
            window.item.map(|item| {
                pages::subscribed(tab, window.payload.version, &[], item, window.elevated)
            })
        };
        if let Some(page) = page {
            self.show(dialog, page);
        }
    }

    fn start(&self, dialog: HWND, action: Action) {
        let job = {
            let mut window = self.window.borrow_mut();
            // A watch never outlives its page into an action, so the two never run at once.
            window.watch = None;
            window.job(action)
        };
        let Some(job) = job else {
            self.show(dialog, pages::not_found("no game folder is chosen"));
            return;
        };
        // The page stays up while the action checks the folder, with nothing on it clickable.
        ui::hold(dialog, true);
        match action::start(job, Waker::new(dialog)) {
            Ok(running) => self.window.borrow_mut().running = Some(running),
            Err(error) => ui::fail(dialog, format!("the action could not start: {error}")),
        }
    }

    fn heard(&self, dialog: HWND, event: Event) {
        match event {
            Event::Started(working) => {
                self.window.borrow_mut().working = Some(working.clone());
                ui::show(dialog, Screen::Working(working));
            }
            Event::Progress(progress) => {
                let working = {
                    let mut window = self.window.borrow_mut();
                    window.working.as_mut().map(|working| {
                        working.advance(progress);
                        working.clone()
                    })
                };
                if let Some(working) = working {
                    ui::progress(dialog, &working);
                }
            }
            Event::Finished(page) => {
                self.end();
                ui::hold(dialog, false);
                self.show(dialog, page);
            }
            Event::Panicked(message) => {
                self.end();
                ui::fail(
                    dialog,
                    format!("the setup stopped on an internal error: {message}"),
                );
            }
        }
    }

    fn end(&self) {
        let running = {
            let mut window = self.window.borrow_mut();
            window.working = None;
            window.running.take()
        };
        if let Some(running) = running {
            running.finish();
        }
    }
}

impl ui::Events for Controller {
    fn opened(&self, dialog: HWND) {
        let first = self.window.borrow().shown.last().cloned();
        if let Some(page) = first {
            ui::show(dialog, Screen::Page(page));
        }
    }

    fn chose(&self, dialog: HWND, index: usize) {
        let Some(choice) = self.window.borrow().choice(index) else {
            return;
        };
        match choice {
            Choice::Run(action) => self.start(dialog, action),
            Choice::ChooseFolder => {
                if let Some(folder) = shell::pick_folder(dialog, "Choose the Scrap Mechanic folder")
                {
                    let page = self.window.borrow_mut().choose(&folder);
                    self.show(dialog, page);
                }
            }
            Choice::Elevate => {
                let folder = self
                    .window
                    .borrow()
                    .game
                    .as_ref()
                    .map(|game| game.folder().to_path_buf());
                let Some(folder) = folder else {
                    return;
                };
                // The window takes no input while the UAC prompt is up, so a second click cannot raise another.
                ui::enable(dialog, false);
                let restarted = shell::restart_as_administrator(dialog, &folder);
                ui::enable(dialog, true);
                match restarted {
                    Ok(true) => ui::close(dialog),
                    Ok(false) => {}
                    Err(error) => self.show(dialog, pages::not_restarted(&error.to_string())),
                }
            }
            Choice::Subscribe => self.subscribe(dialog),
            Choice::Skip => {
                let page = {
                    let window = self.window.borrow();
                    window
                        .item
                        .map(|item| pages::unsubscribed(window.payload.version, item))
                };
                if let Some(page) = page {
                    self.show(dialog, page);
                }
            }
            Choice::Rate => {
                let url = self.window.borrow().item_page();
                if let Some(url) = url {
                    shell::open(dialog, &url);
                }
            }
        }
    }

    fn woken(&self, dialog: HWND) {
        let events = self
            .window
            .borrow()
            .running
            .as_ref()
            .map(Running::take)
            .unwrap_or_default();
        for event in events {
            self.heard(dialog, event);
        }
        let found = self
            .window
            .borrow()
            .watch
            .as_ref()
            .is_some_and(Watch::found);
        if found {
            self.subscribed(dialog);
        }
    }
}

fn status(game: &Game, payload: &Payload<'_>, elevated: bool) -> Page {
    match Survey::of(&game.release()) {
        Ok(survey) => pages::status(
            game.folder(),
            &survey,
            payload,
            elevated,
            subscription::of(game),
        ),
        Err(error) => pages::unreadable(&format!("{error:#}")),
    }
}

#[cfg(test)]
mod tests {
    use retrofit_installer::plan::Bytes;
    use retrofit_testfolder::TestFolder;

    use super::*;
    use crate::pages::{Command, Tab};

    fn offering(action: Action, note: &str) -> Page {
        Page {
            tab: Tab {
                action: "Install",
                done: false,
            },
            notice: None,
            lead: "Install Retrofit 0.4.0?".to_owned(),
            rows: Vec::new(),
            paragraphs: Vec::new(),
            commands: vec![Command {
                choice: Choice::Run(action),
                label: "Install".to_owned(),
                note: vec![note.to_owned()],
            }],
            credit: None,
        }
    }

    const ITEM: u64 = 3_800_956_062;

    fn window() -> Window {
        Window {
            payload: Payload {
                version: "0.4.0".parse().expect("a version"),
                dll: Bytes::new(b"dll").expect("hashed"),
                core: Bytes::new(b"core").expect("hashed"),
                ini: Bytes::new(b"ini").expect("hashed"),
                licences: Bytes::new(b"licences").expect("hashed"),
                proxy: None,
                test_notice: None,
            },
            elevated: false,
            game: None,
            item: None,
            shown: Vec::new(),
            running: None,
            working: None,
            watch: None,
        }
    }

    #[test]
    fn an_action_is_checked_against_the_last_page_that_listed_its_changes() {
        let mut window = window();
        assert_eq!(window.offered(Action::Install), None);
        window.shown.push(offering(Action::Install, "Write A"));
        window.shown.push(offering(Action::Install, "Write B"));
        // "Try again" lists nothing, so the page before it answers.
        window
            .shown
            .push(pages::running("Install", Action::Install));
        assert_eq!(
            window.offered(Action::Install),
            Some(["Write B".to_owned()].as_slice())
        );
        assert_eq!(window.offered(Action::Uninstall), None);
        // With no game folder there is nothing to run the action on.
        assert!(window.job(Action::Install).is_none());
        assert_eq!(window.choice(0), Some(Choice::Run(Action::Install)));
        assert_eq!(window.choice(1), None);
    }

    #[test]
    fn the_item_s_page_opens_only_for_a_build_bound_to_one_not_running_as_administrator() {
        let mut window = window();
        assert_eq!(window.item_page(), None);
        window.item = Some(ITEM);
        assert_eq!(
            window.item_page().as_deref(),
            Some("steam://url/CommunityFilePage/3800956062")
        );
        window.elevated = true;
        assert_eq!(window.item_page(), None);
    }

    #[test]
    fn a_watch_runs_only_while_the_page_shown_waits_for_the_item() {
        let folder = TestFolder::new("setup-window");
        let release = folder.join("Release");
        std::fs::create_dir_all(&release).expect("a temp game folder");
        std::fs::write(release.join("ScrapMechanic.exe"), b"MZ").expect("a stand-in exe");
        let result = std::panic::catch_unwind(|| {
            let mut window = window();
            window.game = Some(Game::at(&folder).expect("a game"));
            let waker = Waker::new(std::ptr::null_mut());
            let absent = crate::subscription::Subscription {
                item: ITEM,
                state: crate::subscription::ItemState::Absent,
            };
            let waiting = pages::subscribe(window.payload.version, absent, &[], false);
            let after = pages::unsubscribed(window.payload.version, ITEM);

            window.watch_for(&waiting, waker);
            assert!(window.watch.is_none(), "a build bound to no item");
            window.item = Some(ITEM);
            window.watch_for(&waiting, waker);
            assert!(window.watch.is_some());
            window.watch_for(&after, waker);
            assert!(window.watch.is_none());
        });
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    }
}
