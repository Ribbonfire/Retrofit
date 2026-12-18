//! The setup's side of Retrofit's Steam Workshop item: its state in Steam for the game, the addresses of its page, and
//! a watch that runs while a page waits for the item. A build bound to no item shows none of this.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use retrofit_installer::game::Game;
use retrofit_update::workshop::{self, Presence};

use crate::steam_item::{self, Waiting};

/// How often a waiting page looks for the item.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// The item and its state in Steam.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Subscription {
    pub item: u64,
    pub state: ItemState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemState {
    Subscribed,
    /// Steam is downloading it: a new subscription, or an update.
    Downloading,
    Absent,
    /// Its folder holds no build this setup accepts.
    Refused,
}

impl ItemState {
    fn of(presence: &Presence) -> Self {
        match presence {
            Presence::Present { .. } => Self::Subscribed,
            Presence::Downloading => Self::Downloading,
            Presence::Absent(_) => Self::Absent,
            Presence::Refused(_) => Self::Refused,
        }
    }

    /// Whether Retrofit runs with the item in this state. The core treats an item that is downloading as present.
    pub const fn counts(self) -> bool {
        matches!(self, Self::Subscribed | Self::Downloading)
    }
}

/// The item this build is bound to and its state in Steam for `game`, looked up through the library that lists the
/// game. `None` for a build bound to no item.
pub fn of(game: &Game) -> Option<Subscription> {
    workshop::ITEM.map(|item| found(game, item, steam_item::subscribed))
}

// The item as its folder shows it, unless Steam, asked by `subscribed`, says the account is not subscribed: the folder
// may be there for another account on this PC.
fn found(
    game: &Game,
    item: u64,
    subscribed: impl FnOnce(&Path, u64) -> Option<bool>,
) -> Subscription {
    let mut state = ItemState::of(&workshop::presence(&game.listed_release(), item));
    if state.counts() && subscribed(&game.release(), item) == Some(false) {
        state = ItemState::Absent;
    }
    Subscription { item, state }
}

/// The item's page in the Steam client (Valve's Steam browser protocol: "Opens a Workshop/Greenlight submission").
pub fn steam_url(item: u64) -> String {
    format!("steam://url/CommunityFilePage/{item}")
}

/// The item's page on the web, written out without its scheme.
pub fn web_address(item: u64) -> String {
    format!("steamcommunity.com/sharedfiles/filedetails/?id={item}")
}

/// Polls for the item on its own thread until Steam has it, then calls `wake`. Dropping the watch stops the thread.
pub struct Watch {
    // Dropped with the watch, which ends the thread at its next poll.
    _stop: Sender<()>,
    found: Receiver<()>,
}

impl Watch {
    /// Watches for `item` for `game`: its folder, then Steam's word that the account is subscribed.
    pub fn start(game: &Game, item: u64, wake: impl Fn() + Send + 'static) -> io::Result<Self> {
        let listed = game.listed_release();
        // A page that waits although the folder is there waits because Steam said no.
        let refused = ItemState::of(&workshop::presence(&listed, item)).counts();
        let mut waiting = Waiting::new(game.release(), item, refused);
        Self::every(LOOK_EVERY, listed, item, move || waiting.over(), wake)
    }

    fn every(
        interval: Duration,
        release: PathBuf,
        item: u64,
        mut subscribed: impl FnMut() -> bool + Send + 'static,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let (stop, stopped) = mpsc::channel();
        let (seen, found) = mpsc::channel();
        thread::Builder::new()
            .name("retrofit-watch".to_owned())
            .spawn(move || {
                loop {
                    if ItemState::of(&workshop::presence(&release, item)).counts() && subscribed() {
                        if seen.send(()).is_ok() {
                            wake();
                        }
                        return;
                    }
                    match stopped.recv_timeout(interval) {
                        Err(RecvTimeoutError::Timeout) => {}
                        Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            })?;
        Ok(Self { _stop: stop, found })
    }

    /// Whether Steam has the item. Returns `true` only once.
    pub fn found(&self) -> bool {
        self.found.try_recv().is_ok()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use retrofit_testfolder::TestFolder;

    use super::*;

    const ITEM: u64 = 3_800_956_062;

    #[test]
    fn each_presence_maps_to_a_state_and_only_a_subscription_counts() {
        let manifest = retrofit_update::manifest::Manifest::of_core(
            "0.4.0".parse().expect("a version"),
            1,
            b"core",
        )
        .expect("a manifest");
        for (presence, state, counts) in [
            (
                Presence::Present {
                    folder: PathBuf::from("item"),
                    manifest,
                },
                ItemState::Subscribed,
                true,
            ),
            (Presence::Downloading, ItemState::Downloading, true),
            (
                Presence::Absent("none".to_owned()),
                ItemState::Absent,
                false,
            ),
            (
                Presence::Refused("unsigned".to_owned()),
                ItemState::Refused,
                false,
            ),
        ] {
            assert_eq!(ItemState::of(&presence), state);
            assert_eq!(state.counts(), counts, "{state:?}");
        }
    }

    // Steam keeps the item beside the library's path even when a junction leads the game folder elsewhere; the item
    // must still be seen.
    #[test]
    fn the_item_is_seen_for_a_game_moved_out_of_its_library_with_a_junction() {
        let root = TestFolder::new("setup-junction");
        let moved = root.join("moved").join("Scrap Mechanic");
        std::fs::create_dir_all(moved.join("Release")).expect("the moved game folder");
        std::fs::write(moved.join("Release").join("ScrapMechanic.exe"), b"")
            .expect("a stand-in exe");
        let steamapps = root.join("library").join("steamapps");
        let junction = steamapps.join("common").join("Scrap Mechanic");
        std::fs::create_dir_all(junction.parent().expect("common")).expect("the library's common");
        let made = std::process::Command::new("cmd")
            .arg("/C")
            .arg("mklink")
            .arg("/J")
            .arg(&junction)
            .arg(&moved)
            .output()
            .expect("cmd runs");
        assert!(made.status.success(), "{made:?}");
        let downloads = steamapps
            .join(r"workshop\downloads\387990")
            .join(ITEM.to_string());
        std::fs::create_dir_all(downloads).expect("a download folder");

        let game = Game::at(&junction).expect("the game through the junction");
        assert_eq!(
            found(&game, ITEM, |_, _| Some(true)).state,
            ItemState::Downloading
        );
        // Without Steam's answer the folder counts; Steam's no outweighs it.
        assert_eq!(
            found(&game, ITEM, |_, _| None).state,
            ItemState::Downloading
        );
        assert_eq!(
            found(&game, ITEM, |_, _| Some(false)).state,
            ItemState::Absent
        );
    }

    #[test]
    fn the_item_s_page_is_addressed_in_steam_and_on_the_web() {
        assert_eq!(steam_url(ITEM), "steam://url/CommunityFilePage/3800956062");
        assert_eq!(
            web_address(ITEM),
            "steamcommunity.com/sharedfiles/filedetails/?id=3800956062"
        );
    }

    #[test]
    fn the_watch_wakes_the_window_once_steam_has_the_item() {
        let library = TestFolder::new("setup-watch");
        let steamapps = library.join("steamapps");
        let release = steamapps
            .join("common")
            .join("Scrap Mechanic")
            .join("Release");
        std::fs::create_dir_all(&release).expect("a temp game folder");
        let (woken, wakes) = mpsc::channel();
        let says_yes = Arc::new(AtomicBool::new(false));
        let steam = Arc::clone(&says_yes);
        let watch = Watch::every(
            Duration::from_millis(10),
            release,
            ITEM,
            move || steam.load(Ordering::SeqCst),
            move || {
                let _ = woken.send(());
            },
        )
        .expect("watching");

        assert_eq!(
            wakes.recv_timeout(Duration::from_millis(100)),
            Err(RecvTimeoutError::Timeout)
        );
        assert!(!watch.found());
        let downloads = steamapps
            .join("workshop")
            .join("downloads")
            .join("387990")
            .join(ITEM.to_string());
        std::fs::create_dir_all(downloads).expect("a download folder");
        // The folder alone is not enough: Steam has not said yes.
        assert_eq!(
            wakes.recv_timeout(Duration::from_millis(100)),
            Err(RecvTimeoutError::Timeout)
        );
        says_yes.store(true, Ordering::SeqCst);
        assert_eq!(wakes.recv_timeout(Duration::from_secs(10)), Ok(()));
        assert!(watch.found());
        assert!(!watch.found());
    }

    // The thread holds `wake` until it ends, so its sender going away is the thread ending.
    #[test]
    fn dropping_the_watch_ends_its_thread() {
        let library = TestFolder::new("setup-unwatch");
        let release = library.join("Release");
        std::fs::create_dir_all(&release).expect("a temp game folder");
        let (woken, wakes) = mpsc::channel::<()>();
        let watch = Watch::every(
            Duration::from_millis(10),
            release,
            ITEM,
            || true,
            move || {
                let _ = woken.send(());
            },
        )
        .expect("watching");
        assert_eq!(
            wakes.recv_timeout(Duration::from_millis(50)),
            Err(RecvTimeoutError::Timeout)
        );
        drop(watch);
        assert_eq!(
            wakes.recv_timeout(Duration::from_secs(10)),
            Err(RecvTimeoutError::Disconnected)
        );
    }
}
